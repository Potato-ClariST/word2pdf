import JSZip from 'jszip';
import buildRsTemplate from '../../rust-app/build.rs?raw';
import converterRsTemplate from '../../rust-app/src/converter.rs?raw';
import mainRsTemplate from '../../rust-app/src/main.rs?raw';
import rootReadmeTemplate from '../../README.md?raw';
import zhReadmeTemplate from '../../README.zh-TW.md?raw';

export type EngineMode = 'Auto' | 'WordCom' | 'LibreOffice';
export type ConflictMode = 'Overwrite' | 'SkipExisting' | 'AutoRename';
export type AppLang = 'En' | 'ZhTw';

export interface ExeConfig {
  exeName: string;
  githubRepo: string;
  defaultEngine: EngineMode;
  mirrorSubfolders: boolean;
  defaultConflict: ConflictMode;
  workerThreads: number;
  stripBinarySize: boolean;
  defaultLanguage: AppLang;
}

export const DEFAULT_EXE_CONFIG: ExeConfig = {
  exeName: 'DocxDrop',
  githubRepo: '',
  defaultEngine: 'Auto',
  mirrorSubfolders: true,
  defaultConflict: 'Overwrite',
  workerThreads: 2,
  stripBinarySize: true,
  defaultLanguage: 'En',
};

export interface BundleFile {
  path: string;
  label: string;
  language: 'yaml' | 'toml' | 'rust' | 'markdown';
  content: string;
}

export function sanitizeExeName(raw: string): string {
  const cleaned = raw.replace(/[^a-zA-Z0-9_-]/g, '').trim();
  return cleaned.length > 0 ? cleaned : 'DocxDrop';
}

export function generateCargoToml(cfg: ExeConfig): string {
  const crateName = sanitizeExeName(cfg.exeName).toLowerCase();
  const releaseBlock = cfg.stripBinarySize
    ? `[profile.release]
opt-level = "z"
lto = "fat"
codegen-units = 1
panic = "abort"
strip = true`
    : `[profile.release]
opt-level = 3
lto = "thin"`;

  return `[package]
name = "${crateName}"
version = "0.1.0"
edition = "2021"
description = "Ultra-lightweight drag-and-drop batch Word-to-PDF converter preserving original formatting and layout"

[target.'cfg(windows)'.dependencies]
windows-sys = { version = "0.59", features = [
    "Win32_Foundation",
    "Win32_Graphics_Gdi",
    "Win32_System_Com",
    "Win32_System_LibraryLoader",
    "Win32_UI_Controls",
    "Win32_UI_Controls_Dialogs",
    "Win32_UI_Input_KeyboardAndMouse",
    "Win32_UI_Shell",
    "Win32_UI_Shell_Common",
    "Win32_UI_WindowsAndMessaging",
] }

[target.'cfg(windows)'.build-dependencies]
embed-manifest = "1"

${releaseBlock}
`;
}

export function generateWorkflowYaml(cfg: ExeConfig): string {
  const exeBase = sanitizeExeName(cfg.exeName);
  const crateName = exeBase.toLowerCase();

  return `name: Build Windows Release EXE

on:
  push:
    branches:
      - main
      - master
    tags:
      - "v*"
  workflow_dispatch:
    inputs:
      release_tag:
        description: "Release tag to create or update (default: v0.1.0)"
        required: false
        default: "v0.1.0"
        type: string
      publish_release:
        description: "Publish to GitHub Releases"
        required: false
        default: true
        type: boolean

permissions:
  contents: write

jobs:
  build-windows-exe:
    name: Build ${exeBase}.exe (x86_64-pc-windows-msvc)
    runs-on: windows-latest
    defaults:
      run:
        working-directory: rust-app

    steps:
      - name: Checkout repository
        uses: actions/checkout@v4
        with:
          fetch-depth: 0

      - name: Install Rust stable toolchain
        uses: dtolnay/rust-toolchain@stable
        with:
          targets: x86_64-pc-windows-msvc

      - name: Run unit tests
        run: cargo test --verbose

      - name: Build size-optimized release EXE
        run: cargo build --release --target x86_64-pc-windows-msvc

      - name: Prepare release binary
        shell: pwsh
        working-directory: .
        run: |
          New-Item -ItemType Directory -Force -Path dist-exe | Out-Null
          Copy-Item "rust-app/target/x86_64-pc-windows-msvc/release/${crateName}.exe" "dist-exe/${exeBase}.exe"
          Get-Item "dist-exe/${exeBase}.exe" | Select-Object Name, Length

      - name: Determine release tag
        id: release_meta
        shell: pwsh
        working-directory: .
        run: |
          if ("\${{ github.ref }}".StartsWith("refs/tags/v")) {
            $tag = "\${{ github.ref_name }}"
          } elseif ("\${{ github.event_name }}" -eq "workflow_dispatch" -and -not [string]::IsNullOrWhiteSpace("\${{ inputs.release_tag }}")) {
            $tag = "\${{ inputs.release_tag }}".Trim()
          } else {
            $existing = git tag -l "v*" --sort=-v:refname
            $firstTag = ($existing | Select-Object -First 1)
            if ([string]::IsNullOrWhiteSpace($firstTag)) {
              $tag = "v0.1.0"
            } else {
              $tag = $firstTag.Trim()
            }
          }
          "tag=$tag" | Out-File -FilePath $env:GITHUB_OUTPUT -Append -Encoding utf8

      - name: Upload ${exeBase}.exe workflow artifact
        uses: actions/upload-artifact@v4
        with:
          name: ${exeBase}-Windows-x64
          path: dist-exe/${exeBase}.exe
          if-no-files-found: error

      - name: Publish GitHub Release
        if: github.event_name != 'pull_request' && (github.event_name != 'workflow_dispatch' || inputs.publish_release == true)
        uses: softprops/action-gh-release@v2
        with:
          tag_name: \${{ steps.release_meta.outputs.tag }}
          name: ${exeBase} \${{ steps.release_meta.outputs.tag }}
          make_latest: true
          generate_release_notes: true
          files: dist-exe/${exeBase}.exe

      - name: Sync README download links with repository URL
        if: startsWith(github.ref, 'refs/heads/')
        continue-on-error: true
        shell: pwsh
        working-directory: .
        run: |
          $repo = "\${{ github.repository }}"
          $changed = $false
          foreach ($file in @("README.md", "README.zh-TW.md", "rust-app/README.md")) {
            if (Test-Path $file) {
              $content = Get-Content $file -Raw -Encoding utf8
              if ($content.Contains("YOUR_USERNAME/word2pdf")) {
                $updated = $content.Replace("YOUR_USERNAME/word2pdf", $repo)
                Set-Content -Path $file -Value $updated -Encoding utf8 -NoNewline
                $changed = $true
              }
            }
          }
          if ($changed) {
            git config user.name "github-actions[bot]"
            git config user.email "41898282+github-actions[bot]@users.noreply.github.com"
            git add README.md README.zh-TW.md rust-app/README.md
            git commit -m "docs: link README directly to GitHub Releases [skip ci]"
            git push
          }
`;
}

export function generateBuildRs(cfg: ExeConfig): string {
  const exeBase = sanitizeExeName(cfg.exeName);
  return buildRsTemplate.replace('new_manifest("DocxDrop")', `new_manifest("${exeBase}")`);
}

export function generateConverterRs(cfg: ExeConfig): string {
  const threads = Math.max(1, Math.min(4, cfg.workerThreads));
  return converterRsTemplate
    .replace('mirror_subfolders: true,', `mirror_subfolders: ${cfg.mirrorSubfolders},`)
    .replace(
      'conflict_policy: ConflictPolicy::Overwrite,',
      `conflict_policy: ConflictPolicy::${cfg.defaultConflict},`,
    )
    .replace(
      'engine_preference: EnginePreference::Auto,',
      `engine_preference: EnginePreference::${cfg.defaultEngine},`,
    )
    .replace('worker_threads: threads,', `worker_threads: ${threads},`)
    .replace('language: UiLanguage::En,', `language: UiLanguage::${cfg.defaultLanguage},`);
}

export function generateMainRs(cfg: ExeConfig): string {
  const exeTitle = sanitizeExeName(cfg.exeName);
  return mainRsTemplate
    .replaceAll('"DocxDrop — Batch Word to PDF"', `"${exeTitle} — Batch Word to PDF"`)
    .replaceAll('"DocxDrop — Word 批次轉 PDF"', `"${exeTitle} — Word 批次轉 PDF"`)
    .replaceAll('"DocxDrop · Batch Word to PDF"', `"${exeTitle} · Batch Word to PDF"`)
    .replaceAll('"DocxDrop · Word 批次轉 PDF"', `"${exeTitle} · Word 批次轉 PDF"`);
}

export function generateReadme(template: string, cfg: ExeConfig): string {
  const exeBase = sanitizeExeName(cfg.exeName);
  const cleanedRepo = cfg.githubRepo
    .trim()
    .replace(/^https?:\/\/github\.com\//i, '')
    .replace(/\.git$/i, '')
    .replace(/^\/+|\/+$/g, '');
  let out = template;
  if (cleanedRepo.includes('/')) {
    out = out.replaceAll('YOUR_USERNAME/word2pdf', cleanedRepo);
  }
  if (exeBase !== 'DocxDrop') {
    out = out.replaceAll('DocxDrop.exe', `${exeBase}.exe`);
  }
  return out;
}

export function getBundleFiles(cfg: ExeConfig): BundleFile[] {
  return [
    {
      path: '.github/workflows/release-exe.yml',
      label: 'GitHub Action (.yml)',
      language: 'yaml',
      content: generateWorkflowYaml(cfg),
    },
    {
      path: 'rust-app/Cargo.toml',
      label: 'Cargo.toml',
      language: 'toml',
      content: generateCargoToml(cfg),
    },
    {
      path: 'rust-app/build.rs',
      label: 'build.rs',
      language: 'rust',
      content: generateBuildRs(cfg),
    },
    {
      path: 'rust-app/src/main.rs',
      label: 'src/main.rs',
      language: 'rust',
      content: generateMainRs(cfg),
    },
    {
      path: 'rust-app/src/converter.rs',
      label: 'src/converter.rs',
      language: 'rust',
      content: generateConverterRs(cfg),
    },
    {
      path: 'README.md',
      label: 'README.md',
      language: 'markdown',
      content: generateReadme(rootReadmeTemplate, cfg),
    },
    {
      path: 'README.zh-TW.md',
      label: 'README.zh-TW.md',
      language: 'markdown',
      content: generateReadme(zhReadmeTemplate, cfg),
    },
  ];
}

export async function downloadRepoBundleZip(cfg: ExeConfig): Promise<void> {
  const zip = new JSZip();
  const files = getBundleFiles(cfg);
  for (const f of files) {
    zip.file(f.path, f.content);
  }
  const blob = await zip.generateAsync({ type: 'blob' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = `${sanitizeExeName(cfg.exeName).toLowerCase()}-rust-github-action.zip`;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  URL.revokeObjectURL(url);
}
