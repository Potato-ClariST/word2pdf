import { useEffect, useMemo, useState } from 'react';
import {
  AppWindow,
  Check,
  Code2,
  Copy,
  Download,
  GitBranch,
  Languages,
  RotateCcw,
} from 'lucide-react';
import { CodeInspector } from './components/CodeInspector';
import { WindowSimulator } from './components/WindowSimulator';
import {
  AppLang,
  ConflictMode,
  DEFAULT_EXE_CONFIG,
  downloadRepoBundleZip,
  EngineMode,
  ExeConfig,
  getBundleFiles,
  sanitizeExeName,
} from './lib/rustProjectBundle';

type ActiveSection = 'release' | 'preview' | 'source';

const STORAGE_KEY = 'docxdrop_exe_config_v2';
const UI_LANG_KEY = 'docxdrop_ui_lang_v1';

export default function App() {
  const [section, setSection] = useState<ActiveSection>('release');
  const [uiLang, setUiLang] = useState<AppLang>(() => {
    try {
      const saved = localStorage.getItem(UI_LANG_KEY);
      if (saved === 'ZhTw' || saved === 'En') return saved;
    } catch {
      // Ignore storage errors
    }
    return 'En';
  });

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

  useEffect(() => {
    try {
      localStorage.setItem(UI_LANG_KEY, uiLang);
    } catch {
      // Ignore storage errors
    }
  }, [uiLang]);

  const bundleFiles = useMemo(() => getBundleFiles(config), [config]);
  const exeBase = sanitizeExeName(config.exeName);
  const cleanedRepo = config.githubRepo
    .trim()
    .replace(/^https?:\/\/github\.com\//i, '')
    .replace(/\.git$/i, '')
    .replace(/^\/+|\/+$/g, '');
  const releaseRepoSlug = cleanedRepo.includes('/') ? cleanedRepo : 'YOUR_USERNAME/word2pdf';
  const directDownloadUrl = `https://github.com/${releaseRepoSlug}/releases/latest/download/${exeBase}.exe`;
  const releaseTagCommand = 'git tag v0.1.0 && git push origin v0.1.0';
  const isZh = uiLang === 'ZhTw';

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
      ? isZh
        ? 'GitHub Actions 自動建置與發布'
        : 'GitHub Actions & Release Builder'
      : section === 'preview'
        ? isZh
          ? '桌面 .exe 視窗互動預覽'
          : 'Native .exe Window Preview'
        : isZh
          ? 'Rust 原始碼與工作流程檢視'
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
              <span>{isZh ? 'GitHub Actions 建置' : 'GitHub Actions Build'}</span>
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
              <span>{isZh ? '視窗互動預覽' : 'Window Preview'}</span>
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
              <span>{isZh ? '原始碼與工作流程' : 'Source & Workflow'}</span>
            </button>
          </nav>
        </div>

        <div className="px-2 pt-4 border-t border-slate-200 space-y-3 text-xs text-slate-500">
          <div className="space-y-1">
            <div className="font-medium text-slate-700">
              {isZh ? '目標執行檔' : 'Target Binary'}
            </div>
            <div className="font-mono tabular-nums">{exeBase}.exe · x86_64 Windows</div>
            <div>{isZh ? '純 Win32 API · < 500 KB / ~5 MB RAM' : 'Pure Win32 · < 500 KB / ~5 MB RAM'}</div>
          </div>

          <button
            type="button"
            onClick={() => setUiLang(isZh ? 'En' : 'ZhTw')}
            className="w-full inline-flex items-center justify-center gap-2 px-3 py-1.5 text-xs font-medium text-slate-700 bg-slate-50 border border-slate-200 rounded-md hover:bg-slate-100 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
          >
            <Languages className="w-3.5 h-3.5" />
            <span>{isZh ? 'Switch to English' : '切換至繁體中文'}</span>
          </button>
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
              {downloading
                ? isZh
                  ? '打包中...'
                  : 'Packaging...'
                : isZh
                  ? '下載完整專案 (.zip)'
                  : 'Download Crate (.zip)'}
            </button>
          </div>
        </header>

        {/* Mobile Section Switcher */}
        <div className="flex md:hidden items-center justify-between gap-2 px-4 py-2 bg-white border-b border-slate-200 overflow-x-auto">
          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={() => setSection('release')}
              className={`px-3 py-1.5 text-xs font-medium rounded-md whitespace-nowrap shrink-0 ${
                section === 'release' ? 'bg-orange-50 text-orange-800' : 'text-slate-600'
              }`}
            >
              {isZh ? 'GitHub Actions' : 'GitHub Actions'}
            </button>
            <button
              type="button"
              onClick={() => setSection('preview')}
              className={`px-3 py-1.5 text-xs font-medium rounded-md whitespace-nowrap shrink-0 ${
                section === 'preview' ? 'bg-orange-50 text-orange-800' : 'text-slate-600'
              }`}
            >
              {isZh ? '視窗預覽' : 'Window Preview'}
            </button>
            <button
              type="button"
              onClick={() => setSection('source')}
              className={`px-3 py-1.5 text-xs font-medium rounded-md whitespace-nowrap shrink-0 ${
                section === 'source' ? 'bg-orange-50 text-orange-800' : 'text-slate-600'
              }`}
            >
              {isZh ? '原始碼' : 'Source'}
            </button>
          </div>

          <button
            type="button"
            onClick={() => setUiLang(isZh ? 'En' : 'ZhTw')}
            className="px-2.5 py-1 text-xs font-medium text-slate-700 bg-slate-100 rounded-md whitespace-nowrap shrink-0"
          >
            {isZh ? 'EN' : '繁中'}
          </button>
        </div>

        {/* Viewport Canvas */}
        <main className="flex-1 p-6 lg:p-8 max-w-6xl w-full mx-auto space-y-6">
          {section === 'release' && (
            <>
              <section className="bg-white border border-slate-200 rounded-xl p-6 space-y-5">
                <div className="space-y-1.5">
                  <h1 className="text-xl font-bold text-slate-900 text-balance">
                    {isZh
                      ? `透過 GitHub Actions 建置並下載 ${exeBase}.exe`
                      : `Build & Download ${exeBase}.exe via GitHub Actions`}
                  </h1>
                  <p className="text-sm text-slate-600 max-w-3xl leading-relaxed">
                    {isZh ? (
                      <>
                        完整的 Rust 桌面應用程式與 Windows GitHub Actions 流程已直接建置於此儲存庫中。推送至 GitHub 後即可在{' '}
                        <span className="font-mono text-slate-800">windows-latest</span> 自動編譯獨立執行檔{' '}
                        <span className="font-mono text-slate-800">{exeBase}.exe</span>，本機無需安裝 Rust。
                      </>
                    ) : (
                      <>
                        The complete Rust desktop project and Windows GitHub Actions workflow are committed directly in this repository. Push to GitHub to compile a standalone{' '}
                        <span className="font-mono text-slate-800">{exeBase}.exe</span> on{' '}
                        <span className="font-mono text-slate-800">windows-latest</span> with zero local Rust setup.
                      </>
                    )}
                  </p>
                </div>

                <div className="grid grid-cols-1 md:grid-cols-3 gap-4 pt-2">
                  <div className="p-4 border border-slate-200 rounded-lg space-y-1.5">
                    <div className="text-xs font-mono text-slate-500">
                      {isZh ? '01 · 推送儲存庫' : '01 · Push Repository'}
                    </div>
                    <div className="text-sm font-semibold text-slate-900">
                      {isZh ? '同步至 GitHub' : 'Sync to GitHub'}
                    </div>
                    <p className="text-xs text-slate-600 leading-relaxed">
                      {isZh ? (
                        <>
                          將此專案匯出至 GitHub，或將下載的 <span className="font-mono">.zip</span> 解壓縮至儲存庫根目錄，啟用{' '}
                          <span className="font-mono">.github/workflows/release-exe.yml</span>。
                        </>
                      ) : (
                        <>
                          Export this workspace to GitHub or extract the downloaded{' '}
                          <span className="font-mono">.zip</span> into a repo root so{' '}
                          <span className="font-mono">.github/workflows/release-exe.yml</span> is active.
                        </>
                      )}
                    </p>
                  </div>

                  <div className="p-4 border border-slate-200 rounded-lg space-y-1.5">
                    <div className="text-xs font-mono text-slate-500">
                      {isZh ? '02 · 雲端自動編譯' : '02 · Cloud Compilation'}
                    </div>
                    <div className="text-sm font-semibold text-slate-900">
                      {isZh ? 'Windows 自動發布 v0.1.0' : 'Auto-Publish v0.1.0 Release'}
                    </div>
                    <p className="text-xs text-slate-600 leading-relaxed">
                      {isZh ? (
                        <>
                          推送至 <span className="font-mono">main</span> 或執行{' '}
                          <span className="font-mono">Run workflow</span> 會執行{' '}
                          <span className="font-mono">cargo test</span>、編譯{' '}
                          <span className="font-mono">{exeBase}.exe</span> 並自動建立{' '}
                          <span className="font-mono">v0.1.0</span> Release。
                        </>
                      ) : (
                        <>
                          Pushing to <span className="font-mono">main</span> or running{' '}
                          <span className="font-mono">Run workflow</span> runs{' '}
                          <span className="font-mono">cargo test</span>, builds{' '}
                          <span className="font-mono">{exeBase}.exe</span>, and publishes{' '}
                          <span className="font-mono">v0.1.0</span> automatically.
                        </>
                      )}
                    </p>
                  </div>

                  <div className="p-4 border border-slate-200 rounded-lg space-y-1.5">
                    <div className="text-xs font-mono text-slate-500">
                      {isZh ? '03 · README 一鍵下載' : '03 · Direct README Link'}
                    </div>
                    <div className="text-sm font-semibold text-slate-900">
                      {isZh ? `點擊下載 ${exeBase}.exe` : `One-Click ${exeBase}.exe`}
                    </div>
                    <p className="text-xs text-slate-600 leading-relaxed">
                      {isZh ? (
                        <>
                          工作流程會自動將 README 中的下載連結指向您的 GitHub 儲存庫，訪客點擊即可直接下載最新{' '}
                          <span className="font-mono">{exeBase}.exe</span>。
                        </>
                      ) : (
                        <>
                          The runner syncs README links to your GitHub repo so visitors can click and download{' '}
                          <span className="font-mono">{exeBase}.exe</span> straight from Releases.
                        </>
                      )}
                    </p>
                  </div>
                </div>

                <div className="flex flex-wrap items-center justify-between gap-3 pt-2 border-t border-slate-200">
                  <div className="text-xs text-slate-600 space-y-0.5">
                    <div>
                      {isZh
                        ? 'README 直接下載連結（推送至 main 後會自動替換為您的儲存庫）：'
                        : 'Direct README release download URL (auto-synced to your repo on first push):'}
                    </div>
                    <div className="font-mono text-[11px] text-slate-800 break-all">
                      {directDownloadUrl}
                    </div>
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
                      {copiedCmd ? (isZh ? '已複製' : 'Copied') : isZh ? '複製' : 'Copy'}
                    </button>
                  </div>
                </div>
              </section>

              {/* Build Defaults Configuration */}
              <section className="bg-white border border-slate-200 rounded-xl p-6 space-y-5">
                <div className="flex flex-wrap items-center justify-between gap-4 border-b border-slate-200 pb-4">
                  <div>
                    <h2 className="text-base font-semibold text-slate-900">
                      {isZh ? '執行檔預設參數與建置設定' : 'Executable Defaults & Build Profile'}
                    </h2>
                    <p className="text-xs text-slate-500 mt-0.5">
                      {isZh
                        ? '調整下列預設值會同步更新產生的 Rust 程式碼、工作流程 YAML 與下載壓縮檔。'
                        : 'Customizing these defaults updates the generated Rust code, workflow YAML, and downloadable archive.'}
                    </p>
                  </div>
                  <button
                    type="button"
                    onClick={() => setConfig(DEFAULT_EXE_CONFIG)}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-slate-600 hover:text-slate-900 border border-slate-200 rounded-md hover:bg-slate-50 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
                  >
                    <RotateCcw className="w-3.5 h-3.5" />
                    {isZh ? '重設預設值' : 'Reset Defaults'}
                  </button>
                </div>

                <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-5">
                  <label className="block space-y-1.5">
                    <span className="text-xs font-medium text-slate-700">
                      {isZh ? '執行檔名稱' : 'Executable Name'}
                    </span>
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
                      {isZh ? 'GitHub 儲存庫（選填，owner/repo）' : 'GitHub Repo (optional, owner/repo)'}
                    </span>
                    <input
                      type="text"
                      value={config.githubRepo}
                      onChange={(e) => setConfig({ ...config, githubRepo: e.target.value })}
                      placeholder="username/word2pdf"
                      className="w-full px-3 py-2 text-sm font-mono bg-slate-50 border border-slate-300 rounded-lg focus:outline-none focus:border-orange-700"
                    />
                  </label>

                  <label className="block space-y-1.5">
                    <span className="text-xs font-medium text-slate-700">
                      {isZh ? '預設轉檔引擎' : 'Default Layout Engine'}
                    </span>
                    <select
                      value={config.defaultEngine}
                      onChange={(e) =>
                        setConfig({ ...config, defaultEngine: e.target.value as EngineMode })
                      }
                      className="w-full px-3 py-2 text-sm bg-white border border-slate-300 rounded-lg focus:outline-none focus:border-orange-700"
                    >
                      <option value="Auto">
                        {isZh ? '自動偵測（MS Word 或 LibreOffice）' : 'Auto (MS Word COM or LibreOffice)'}
                      </option>
                      <option value="WordCom">
                        {isZh ? '僅限 Microsoft Word COM' : 'Microsoft Word COM Only'}
                      </option>
                      <option value="LibreOffice">
                        {isZh ? '僅限 LibreOffice 並行模式' : 'LibreOffice Parallel Only'}
                      </option>
                    </select>
                  </label>

                  <label className="block space-y-1.5">
                    <span className="text-xs font-medium text-slate-700">
                      {isZh ? '預設重複檔案處理' : 'Default Conflict Policy'}
                    </span>
                    <select
                      value={config.defaultConflict}
                      onChange={(e) =>
                        setConfig({ ...config, defaultConflict: e.target.value as ConflictMode })
                      }
                      className="w-full px-3 py-2 text-sm bg-white border border-slate-300 rounded-lg focus:outline-none focus:border-orange-700"
                    >
                      <option value="Overwrite">
                        {isZh ? '覆蓋現有 PDF' : 'Overwrite existing PDF'}
                      </option>
                      <option value="SkipExisting">
                        {isZh ? '略過現有 PDF' : 'Skip existing PDF'}
                      </option>
                      <option value="AutoRename">
                        {isZh ? '自動重新命名 (1), (2)' : 'Auto-rename (1), (2)'}
                      </option>
                    </select>
                  </label>

                  <label className="block space-y-1.5">
                    <span className="text-xs font-medium text-slate-700">
                      {isZh ? '預設介面語言（.exe）' : 'Default .exe UI Language'}
                    </span>
                    <select
                      value={config.defaultLanguage}
                      onChange={(e) =>
                        setConfig({ ...config, defaultLanguage: e.target.value as AppLang })
                      }
                      className="w-full px-3 py-2 text-sm bg-white border border-slate-300 rounded-lg focus:outline-none focus:border-orange-700"
                    >
                      <option value="En">English</option>
                      <option value="ZhTw">繁體中文 (Traditional Chinese)</option>
                    </select>
                  </label>

                  <label className="block space-y-1.5">
                    <span className="text-xs font-medium text-slate-700">
                      {isZh ? 'LibreOffice 並行執行緒數' : 'Parallel LibreOffice Workers'}
                    </span>
                    <input
                      type="number"
                      min={1}
                      max={4}
                      value={config.workerThreads}
                      onChange={(e) =>
                        setConfig({
                          ...config,
                          workerThreads: Math.max(1, Math.min(4, Number(e.target.value) || 1)),
                        })
                      }
                      className="w-full px-3 py-2 text-sm font-mono tabular-nums bg-slate-50 border border-slate-300 rounded-lg focus:outline-none focus:border-orange-700"
                    />
                  </label>

                  <div className="space-y-2 pt-2">
                    <label className="inline-flex items-center gap-2.5 text-sm text-slate-700 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={config.mirrorSubfolders}
                        onChange={(e) =>
                          setConfig({ ...config, mirrorSubfolders: e.target.checked })
                        }
                        className="rounded border-slate-300 accent-orange-700"
                      />
                      <span>
                        {isZh ? '預設保留子資料夾結構' : 'Mirror nested folders by default'}
                      </span>
                    </label>

                    <label className="inline-flex items-center gap-2.5 text-sm text-slate-700 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={config.stripBinarySize}
                        onChange={(e) =>
                          setConfig({ ...config, stripBinarySize: e.target.checked })
                        }
                        className="rounded border-slate-300 accent-orange-700"
                      />
                      <span>
                        {isZh ? '最佳化執行檔體積（LTO + strip）' : 'Size-optimized release (LTO + strip)'}
                      </span>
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
                  {isZh ? '桌面視窗互動預覽' : 'Interactive Desktop Window Preview'}
                </h1>
                <p className="text-sm text-slate-600 mt-1">
                  {isZh ? (
                    <>
                      可直接測試拖曳匯入、輸出資料夾設定與雙語切換流程，畫面結構與原生 Rust{' '}
                      <span className="font-mono">Win32</span> 桌面視窗一致。
                    </>
                  ) : (
                    <>
                      Test the drag-and-drop workflow, folder mirroring toggle, and queue progression mirrored directly from the native Rust{' '}
                      <span className="font-mono">Win32</span> window.
                    </>
                  )}
                </p>
              </div>
              <WindowSimulator config={config} uiLang={uiLang} />
            </section>
          )}

          {section === 'source' && (
            <section className="space-y-4">
              <div>
                <h1 className="text-xl font-bold text-slate-900">
                  {isZh ? 'Rust 專案原始碼與 GitHub Actions 工作流程' : 'Rust Crate & GitHub Actions Source'}
                </h1>
                <p className="text-sm text-slate-600 mt-1">
                  {isZh
                    ? '檢視用於 Windows 自動編譯的 YAML 工作流程、Cargo 設定檔、雙語原生視窗與轉檔引擎程式碼。'
                    : 'Inspect the exact workflow YAML, Cargo manifest, native GUI entry point, and batch conversion engine packaged for Windows compilation.'}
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
