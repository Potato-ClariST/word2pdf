import { useEffect, useMemo, useState } from 'react';
import {
  AppWindow,
  Check,
  Code2,
  Copy,
  Download,
  GitBranch,
  RotateCcw,
} from 'lucide-react';
import { CodeInspector } from './components/CodeInspector';
import { WindowSimulator } from './components/WindowSimulator';
import {
  ConflictMode,
  DEFAULT_EXE_CONFIG,
  downloadRepoBundleZip,
  EngineMode,
  ExeConfig,
  getBundleFiles,
  sanitizeExeName,
} from './lib/rustProjectBundle';

type ActiveSection = 'release' | 'preview' | 'source';

const STORAGE_KEY = 'docxdrop_exe_config_v1';

export default function App() {
  const [section, setSection] = useState<ActiveSection>('release');
  const [config, setConfig] = useState<ExeConfig>(() => {
    try {
      const saved = localStorage.getItem(STORAGE_KEY);
      if (saved) {
        return { ...DEFAULT_EXE_CONFIG, ...JSON.parse(saved) };
      }
    } catch {
      // Ignore storage errors
    }
    return DEFAULT_EXE_CONFIG;
  });
  const [downloading, setDownloading] = useState(false);
  const [copiedCmd, setCopiedCmd] = useState(false);

  useEffect(() => {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(config));
    } catch {
      // Ignore storage errors
    }
  }, [config]);

  const bundleFiles = useMemo(() => getBundleFiles(config), [config]);
  const exeBase = sanitizeExeName(config.exeName);
  const releaseTagCommand = 'git tag v0.1.0 && git push origin v0.1.0';

  const handleDownloadZip = async () => {
    setDownloading(true);
    try {
      await downloadRepoBundleZip(config);
    } finally {
      setDownloading(false);
    }
  };

  const handleCopyTagCommand = async () => {
    await navigator.clipboard.writeText(releaseTagCommand);
    setCopiedCmd(true);
    setTimeout(() => setCopiedCmd(false), 1800);
  };

  const breadcrumbLabel =
    section === 'release'
      ? 'GitHub Actions & Release Builder'
      : section === 'preview'
        ? 'Native .exe Window Preview'
        : 'Rust Source & Workflow Inspector';

  return (
    <div className="min-h-screen flex bg-slate-50 text-slate-900">
      {/* Sidebar Navigation (260px) */}
      <aside className="w-[260px] shrink-0 bg-white border-r border-slate-200 flex flex-col justify-between p-5 hidden md:flex">
        <div className="space-y-8">
          <div className="px-2">
            <span className="text-lg font-bold tracking-tight text-slate-900 whitespace-nowrap">
              {exeBase}
            </span>
          </div>

          <nav className="space-y-1" aria-label="Workspace sections">
            <button
              type="button"
              onClick={() => setSection('release')}
              className={`w-full flex items-center gap-3 px-3 py-2.5 text-sm font-medium rounded-lg transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
                section === 'release'
                  ? 'bg-orange-50 text-orange-800'
                  : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
              }`}
            >
              <GitBranch className="w-4 h-4 shrink-0" />
              <span>GitHub Actions Build</span>
            </button>

            <button
              type="button"
              onClick={() => setSection('preview')}
              className={`w-full flex items-center gap-3 px-3 py-2.5 text-sm font-medium rounded-lg transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
                section === 'preview'
                  ? 'bg-orange-50 text-orange-800'
                  : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
              }`}
            >
              <AppWindow className="w-4 h-4 shrink-0" />
              <span>Window Preview</span>
            </button>

            <button
              type="button"
              onClick={() => setSection('source')}
              className={`w-full flex items-center gap-3 px-3 py-2.5 text-sm font-medium rounded-lg transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
                section === 'source'
                  ? 'bg-orange-50 text-orange-800'
                  : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
              }`}
            >
              <Code2 className="w-4 h-4 shrink-0" />
              <span>Source & Workflow</span>
            </button>
          </nav>
        </div>

        <div className="px-2 pt-4 border-t border-slate-200 text-xs text-slate-500 space-y-1">
          <div className="font-medium text-slate-700">Target Binary</div>
          <div className="font-mono tabular-nums">{exeBase}.exe · x86_64 Windows</div>
          <div>eframe 0.31 · Native GUI</div>
        </div>
      </aside>

      {/* Main Content Area */}
      <div className="flex-1 min-w-0 flex flex-col">
        {/* Top Header */}
        <header className="bg-white border-b border-slate-200 px-6 py-3.5 flex items-center justify-between gap-6">
          <div className="flex items-center gap-2 text-sm text-slate-500 min-w-0">
            <span className="font-semibold text-slate-900 whitespace-nowrap">{exeBase}</span>
            <span aria-hidden="true">/</span>
            <span className="truncate">{breadcrumbLabel}</span>
          </div>

          <div className="flex items-center gap-3 shrink-0">
            <button
              type="button"
              onClick={handleDownloadZip}
              disabled={downloading}
              className="inline-flex items-center gap-2 px-4 py-2 text-xs font-semibold text-white bg-orange-700 rounded-lg hover:bg-orange-800 disabled:opacity-60 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
            >
              <Download className="w-3.5 h-3.5" />
              {downloading ? 'Packaging...' : 'Download Crate (.zip)'}
            </button>
          </div>
        </header>

        {/* Mobile Section Switcher */}
        <div className="flex md:hidden items-center gap-1 px-4 py-2 bg-white border-b border-slate-200 overflow-x-auto">
          <button
            type="button"
            onClick={() => setSection('release')}
            className={`px-3 py-1.5 text-xs font-medium rounded-md whitespace-nowrap shrink-0 ${
              section === 'release' ? 'bg-orange-50 text-orange-800' : 'text-slate-600'
            }`}
          >
            GitHub Actions
          </button>
          <button
            type="button"
            onClick={() => setSection('preview')}
            className={`px-3 py-1.5 text-xs font-medium rounded-md whitespace-nowrap shrink-0 ${
              section === 'preview' ? 'bg-orange-50 text-orange-800' : 'text-slate-600'
            }`}
          >
            Window Preview
          </button>
          <button
            type="button"
            onClick={() => setSection('source')}
            className={`px-3 py-1.5 text-xs font-medium rounded-md whitespace-nowrap shrink-0 ${
              section === 'source' ? 'bg-orange-50 text-orange-800' : 'text-slate-600'
            }`}
          >
            Source & Workflow
          </button>
        </div>

        {/* Viewport Canvas */}
        <main className="flex-1 p-6 lg:p-8 max-w-6xl w-full mx-auto space-y-6">
          {section === 'release' && (
            <>
              <section className="bg-white border border-slate-200 rounded-xl p-6 space-y-5">
                <div className="space-y-1.5">
                  <h1 className="text-xl font-bold text-slate-900 text-balance">
                    Build & Download {exeBase}.exe via GitHub Actions
                  </h1>
                  <p className="text-sm text-slate-600 max-w-3xl leading-relaxed">
                    The complete Rust desktop project and Windows GitHub Actions workflow are committed directly in this repository. Push to GitHub to compile a standalone <span className="font-mono text-slate-800">{exeBase}.exe</span> on <span className="font-mono text-slate-800">windows-latest</span> with zero local Rust setup.
                  </p>
                </div>

                <div className="grid grid-cols-1 md:grid-cols-3 gap-4 pt-2">
                  <div className="p-4 border border-slate-200 rounded-lg space-y-1.5">
                    <div className="text-xs font-mono text-slate-500">01 · Push Repository</div>
                    <div className="text-sm font-semibold text-slate-900">
                      Sync to GitHub
                    </div>
                    <p className="text-xs text-slate-600 leading-relaxed">
                      Export this workspace to GitHub or extract the downloaded <span className="font-mono">.zip</span> into a repo root so <span className="font-mono">.github/workflows/release-exe.yml</span> is active.
                    </p>
                  </div>

                  <div className="p-4 border border-slate-200 rounded-lg space-y-1.5">
                    <div className="text-xs font-mono text-slate-500">02 · Cloud Compilation</div>
                    <div className="text-sm font-semibold text-slate-900">
                      Automatic Windows Build
                    </div>
                    <p className="text-xs text-slate-600 leading-relaxed">
                      Every push to <span className="font-mono">main</span> or manual <span className="font-mono">Run workflow</span> runs <span className="font-mono">cargo test</span> and compiles <span className="font-mono">{exeBase}.exe</span>.
                    </p>
                  </div>

                  <div className="p-4 border border-slate-200 rounded-lg space-y-1.5">
                    <div className="text-xs font-mono text-slate-500">03 · Run Locally</div>
                    <div className="text-sm font-semibold text-slate-900">
                      Download {exeBase}.exe
                    </div>
                    <p className="text-xs text-slate-600 leading-relaxed">
                      Grab <span className="font-mono">{exeBase}-Windows-x64</span> from Actions Artifacts, or push a tag to publish a GitHub Release asset.
                    </p>
                  </div>
                </div>

                <div className="flex flex-wrap items-center justify-between gap-3 pt-2 border-t border-slate-200">
                  <div className="text-xs text-slate-600">
                    Optional tag command to publish directly to GitHub Releases:
                  </div>
                  <div className="flex items-center gap-2">
                    <code className="px-3 py-1.5 text-xs font-mono bg-slate-100 text-slate-800 rounded-md border border-slate-200">
                      {releaseTagCommand}
                    </code>
                    <button
                      type="button"
                      onClick={handleCopyTagCommand}
                      className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-slate-700 bg-white border border-slate-300 rounded-md hover:bg-slate-50 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
                    >
                      {copiedCmd ? (
                        <Check className="w-3.5 h-3.5 text-emerald-700" />
                      ) : (
                        <Copy className="w-3.5 h-3.5" />
                      )}
                      {copiedCmd ? 'Copied' : 'Copy'}
                    </button>
                  </div>
                </div>
              </section>

              {/* Build Defaults Configuration */}
              <section className="bg-white border border-slate-200 rounded-xl p-6 space-y-5">
                <div className="flex flex-wrap items-center justify-between gap-4 border-b border-slate-200 pb-4">
                  <div>
                    <h2 className="text-base font-semibold text-slate-900">
                      Executable Defaults & Build Profile
                    </h2>
                    <p className="text-xs text-slate-500 mt-0.5">
                      Customizing these defaults updates the generated Rust code, workflow YAML, and downloadable archive.
                    </p>
                  </div>
                  <button
                    type="button"
                    onClick={() => setConfig(DEFAULT_EXE_CONFIG)}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-slate-600 hover:text-slate-900 border border-slate-200 rounded-md hover:bg-slate-50 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
                  >
                    <RotateCcw className="w-3.5 h-3.5" />
                    Reset Defaults
                  </button>
                </div>

                <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-5">
                  <label className="block space-y-1.5">
                    <span className="text-xs font-medium text-slate-700">Executable Name</span>
                    <input
                      type="text"
                      value={config.exeName}
                      onChange={(e) => setConfig({ ...config, exeName: e.target.value })}
                      placeholder="DocxDrop"
                      className="w-full px-3 py-2 text-sm font-mono bg-slate-50 border border-slate-300 rounded-lg focus:outline-none focus:border-orange-700"
                    />
                  </label>

                  <label className="block space-y-1.5">
                    <span className="text-xs font-medium text-slate-700">
                      Default Layout Engine
                    </span>
                    <select
                      value={config.defaultEngine}
                      onChange={(e) =>
                        setConfig({ ...config, defaultEngine: e.target.value as EngineMode })
                      }
                      className="w-full px-3 py-2 text-sm bg-white border border-slate-300 rounded-lg focus:outline-none focus:border-orange-700"
                    >
                      <option value="Auto">Auto (MS Word COM or LibreOffice)</option>
                      <option value="WordCom">Microsoft Word COM Only</option>
                      <option value="LibreOffice">LibreOffice Parallel Only</option>
                    </select>
                  </label>

                  <label className="block space-y-1.5">
                    <span className="text-xs font-medium text-slate-700">
                      Default Conflict Policy
                    </span>
                    <select
                      value={config.defaultConflict}
                      onChange={(e) =>
                        setConfig({ ...config, defaultConflict: e.target.value as ConflictMode })
                      }
                      className="w-full px-3 py-2 text-sm bg-white border border-slate-300 rounded-lg focus:outline-none focus:border-orange-700"
                    >
                      <option value="Overwrite">Overwrite existing PDF</option>
                      <option value="SkipExisting">Skip existing PDF</option>
                      <option value="AutoRename">Auto-rename (1), (2)</option>
                    </select>
                  </label>

                  <label className="block space-y-1.5">
                    <span className="text-xs font-medium text-slate-700">
                      Parallel LibreOffice Workers
                    </span>
                    <input
                      type="number"
                      min={1}
                      max={16}
                      value={config.workerThreads}
                      onChange={(e) =>
                        setConfig({
                          ...config,
                          workerThreads: Math.max(1, Math.min(16, Number(e.target.value) || 1)),
                        })
                      }
                      className="w-full px-3 py-2 text-sm font-mono tabular-nums bg-slate-50 border border-slate-300 rounded-lg focus:outline-none focus:border-orange-700"
                    />
                  </label>

                  <div className="flex items-center pt-5">
                    <label className="inline-flex items-center gap-2.5 text-sm text-slate-700 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={config.mirrorSubfolders}
                        onChange={(e) =>
                          setConfig({ ...config, mirrorSubfolders: e.target.checked })
                        }
                        className="rounded border-slate-300 accent-orange-700"
                      />
                      <span>Mirror nested folders by default</span>
                    </label>
                  </div>

                  <div className="flex items-center pt-5">
                    <label className="inline-flex items-center gap-2.5 text-sm text-slate-700 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={config.stripBinarySize}
                        onChange={(e) =>
                          setConfig({ ...config, stripBinarySize: e.target.checked })
                        }
                        className="rounded border-slate-300 accent-orange-700"
                      />
                      <span>Size-optimized release (LTO + strip)</span>
                    </label>
                  </div>
                </div>
              </section>
            </>
          )}

          {section === 'preview' && (
            <section className="space-y-4">
              <div>
                <h1 className="text-xl font-bold text-slate-900">
                  Interactive Desktop Window Preview
                </h1>
                <p className="text-sm text-slate-600 mt-1">
                  Test the drag-and-drop workflow, folder mirroring toggle, and queue progression mirrored directly from the native Rust <span className="font-mono">egui</span> window.
                </p>
              </div>
              <WindowSimulator config={config} />
            </section>
          )}

          {section === 'source' && (
            <section className="space-y-4">
              <div>
                <h1 className="text-xl font-bold text-slate-900">
                  Rust Crate & GitHub Actions Source
                </h1>
                <p className="text-sm text-slate-600 mt-1">
                  Inspect the exact workflow YAML, Cargo manifest, native GUI entry point, and batch conversion engine packaged for Windows compilation.
                </p>
              </div>
              <CodeInspector files={bundleFiles} />
            </section>
          )}
        </main>
      </div>
    </div>
  );
}
