import React, { useRef, useState } from 'react';
import { FolderOpen, Play, Plus, RotateCcw, Square, Upload } from 'lucide-react';
import { ConflictMode, EngineMode, ExeConfig, sanitizeExeName } from '../lib/rustProjectBundle';

type SimStatus = 'Queued' | 'Converting' | 'Done' | 'Skipped';

interface SimFile {
  id: number;
  name: string;
  subdir: string;
  sizeBytes: number;
  status: SimStatus;
  durationMs?: number;
}

const SAMPLE_BATCH: Omit<SimFile, 'id' | 'status' | 'durationMs'>[] = [
  { name: 'Q4_Board_Deck_Summary.docx', subdir: 'Executive', sizeBytes: 1_420_800 },
  { name: 'Master_Services_Agreement_2026.docx', subdir: 'Legal', sizeBytes: 518_400 },
  { name: 'Vendor_Invoice_Template.doc', subdir: 'Finance/AP', sizeBytes: 245_120 },
  { name: 'Engineering_Architecture_Spec.docx', subdir: 'Specs', sizeBytes: 3_190_400 },
  { name: 'Employee_Onboarding_Handbook.docx', subdir: 'HR', sizeBytes: 892_300 },
];

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

interface WindowSimulatorProps {
  config: ExeConfig;
}

export const WindowSimulator: React.FC<WindowSimulatorProps> = ({ config }) => {
  const [outputDir, setOutputDir] = useState('C:\\Users\\Documents\\PDF_Output');
  const [mirrorSubfolders, setMirrorSubfolders] = useState(config.mirrorSubfolders);
  const [conflictPolicy, setConflictPolicy] = useState<ConflictMode>(config.defaultConflict);
  const [engineMode, setEngineMode] = useState<EngineMode>(config.defaultEngine);
  const [queue, setQueue] = useState<SimFile[]>([]);
  const [isDragging, setIsDragging] = useState(false);
  const [isRunning, setIsRunning] = useState(false);
  const [banner, setBanner] = useState('Drop Word files or folders anywhere onto this window.');

  const fileInputRef = useRef<HTMLInputElement>(null);
  const cancelRef = useRef(false);
  const nextIdRef = useRef(1);

  const exeTitle = sanitizeExeName(config.exeName);

  const ingestFileList = (files: FileList | null) => {
    if (!files || files.length === 0) return;
    const added: SimFile[] = [];
    for (let i = 0; i < files.length; i++) {
      const f = files[i];
      if (!/\.(docx|doc|rtf)$/i.test(f.name) || f.name.startsWith('~$')) continue;
      const rel = f.webkitRelativePath || '';
      const parts = rel.split('/');
      const subdir = parts.length > 2 ? parts.slice(1, -1).join('/') : '';
      added.push({
        id: nextIdRef.current++,
        name: f.name,
        subdir,
        sizeBytes: f.size,
        status: 'Queued',
      });
    }
    if (added.length > 0) {
      setQueue((prev) => [...prev, ...added]);
      setBanner(`Added ${added.length} Word document${added.length === 1 ? '' : 's'} to queue.`);
    } else {
      setBanner('No .docx, .doc, or .rtf files found in dropped selection.');
    }
  };

  const loadSampleBatch = () => {
    const seeded = SAMPLE_BATCH.map((item) => ({
      ...item,
      id: nextIdRef.current++,
      status: 'Queued' as SimStatus,
    }));
    setQueue(seeded);
    setBanner(`Loaded ${seeded.length} sample Word files. Ready to convert.`);
  };

  const runSimulatedBatch = async () => {
    if (isRunning || queue.length === 0) return;
    setIsRunning(true);
    cancelRef.current = false;

    const engineLabel =
      engineMode === 'LibreOffice'
        ? `LibreOffice Parallel (${config.workerThreads} workers)`
        : 'Microsoft Word COM (1:1 Layout)';
    setBanner(`Converting using ${engineLabel}...`);

    for (let i = 0; i < queue.length; i++) {
      if (cancelRef.current) break;
      const item = queue[i];
      if (item.status === 'Done') continue;

      setQueue((prev) =>
        prev.map((row) => (row.id === item.id ? { ...row, status: 'Converting' } : row)),
      );

      const delay = 180 + Math.floor(Math.random() * 240);
      await new Promise((res) => setTimeout(res, delay));

      if (cancelRef.current) break;

      const finalStatus: SimStatus =
        conflictPolicy === 'SkipExisting' && i === 2 ? 'Skipped' : 'Done';

      setQueue((prev) =>
        prev.map((row) =>
          row.id === item.id ? { ...row, status: finalStatus, durationMs: delay } : row,
        ),
      );
    }

    setIsRunning(false);
    setBanner(
      cancelRef.current
        ? 'Batch cancelled.'
        : `Finished converting ${queue.length} file(s) into ${outputDir}`,
    );
  };

  const completedCount = queue.filter((q) => q.status === 'Done' || q.status === 'Skipped').length;
  const progressPct = queue.length > 0 ? Math.round((completedCount / queue.length) * 100) : 0;

  return (
    <div className="border border-slate-200 rounded-xl bg-white overflow-hidden">
      {/* Simulated Windows Title Bar */}
      <div className="flex items-center justify-between px-4 py-2.5 bg-slate-100 border-b border-slate-200">
        <div className="flex items-center gap-2 text-xs font-medium text-slate-700">
          <span className="font-semibold text-slate-900">{exeTitle}.exe</span>
          <span aria-hidden="true" className="text-slate-400">·</span>
          <span className="text-slate-500">Interactive Desktop Window Preview</span>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={loadSampleBatch}
            disabled={isRunning}
            className="px-2.5 py-1 text-xs font-medium text-slate-700 bg-white border border-slate-300 rounded-md hover:bg-slate-50 disabled:opacity-50 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
          >
            Load Sample Files
          </button>
        </div>
      </div>

      {/* App Header */}
      <div className="flex items-center justify-between px-5 py-3 bg-white border-b border-slate-200">
        <div className="flex items-baseline gap-2.5">
          <span className="text-base font-bold text-slate-900">{exeTitle}</span>
          <span className="text-xs text-slate-500">Batch Word to PDF</span>
        </div>
        <span className="text-xs font-medium text-emerald-700">
          {engineMode === 'LibreOffice'
            ? 'Engine ready: LibreOffice Headless'
            : 'Engine ready: Microsoft Word (1:1 Layout)'}
        </span>
      </div>

      {/* Main Window Body */}
      <div className="p-4 bg-slate-50 space-y-3">
        {/* Output Directory & Options */}
        <div className="p-3.5 bg-white border border-slate-200 rounded-lg space-y-3">
          <div className="flex flex-wrap items-center gap-2.5">
            <label className="text-xs font-semibold text-slate-800 whitespace-nowrap shrink-0">
              Output Folder:
            </label>
            <input
              type="text"
              value={outputDir}
              disabled={isRunning}
              onChange={(e) => setOutputDir(e.target.value)}
              className="flex-1 min-w-[220px] px-3 py-1.5 text-xs font-mono text-slate-800 bg-slate-50 border border-slate-300 rounded-md focus:outline-none focus:border-orange-700"
            />
            <button
              type="button"
              disabled={isRunning}
              onClick={() =>
                setOutputDir((prev) =>
                  prev.endsWith('PDF_Output')
                    ? 'D:\\Exports\\Client_PDFs'
                    : 'C:\\Users\\Documents\\PDF_Output',
                )
              }
              className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-slate-700 bg-white border border-slate-300 rounded-md hover:bg-slate-50 disabled:opacity-50 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
            >
              <FolderOpen className="w-3.5 h-3.5" />
              Browse...
            </button>
          </div>

          <div className="flex flex-wrap items-center gap-4 pt-1 text-xs text-slate-700">
            <label className="inline-flex items-center gap-2 cursor-pointer">
              <input
                type="checkbox"
                checked={mirrorSubfolders}
                disabled={isRunning}
                onChange={(e) => setMirrorSubfolders(e.target.checked)}
                className="rounded border-slate-300 accent-orange-700"
              />
              <span>Mirror subfolder structure</span>
            </label>

            <span className="text-slate-300" aria-hidden="true">|</span>

            <label className="inline-flex items-center gap-2">
              <span className="text-slate-500">If PDF exists:</span>
              <select
                value={conflictPolicy}
                disabled={isRunning}
                onChange={(e) => setConflictPolicy(e.target.value as ConflictMode)}
                className="px-2 py-1 text-xs bg-white border border-slate-300 rounded-md text-slate-800"
              >
                <option value="Overwrite">Overwrite existing PDF</option>
                <option value="SkipExisting">Skip existing PDF</option>
                <option value="AutoRename">Auto-rename (1), (2)</option>
              </select>
            </label>

            <span className="text-slate-300" aria-hidden="true">|</span>

            <label className="inline-flex items-center gap-2">
              <span className="text-slate-500">Engine:</span>
              <select
                value={engineMode}
                disabled={isRunning}
                onChange={(e) => setEngineMode(e.target.value as EngineMode)}
                className="px-2 py-1 text-xs bg-white border border-slate-300 rounded-md text-slate-800"
              >
                <option value="Auto">Auto (MS Word COM or LibreOffice)</option>
                <option value="WordCom">Microsoft Word (COM)</option>
                <option value="LibreOffice">LibreOffice Headless (Parallel)</option>
              </select>
            </label>
          </div>
        </div>

        {/* Drag & Drop Queue Box */}
        <div
          onDragOver={(e) => {
            e.preventDefault();
            if (!isRunning) setIsDragging(true);
          }}
          onDragLeave={() => setIsDragging(false)}
          onDrop={(e) => {
            e.preventDefault();
            setIsDragging(false);
            if (!isRunning) ingestFileList(e.dataTransfer.files);
          }}
          className={`p-3.5 rounded-lg border transition-colors ${
            isDragging
              ? 'bg-orange-50/70 border-orange-700 border-2'
              : 'bg-white border-slate-200'
          }`}
        >
          <div className="flex flex-wrap items-center justify-between gap-3 pb-3 border-b border-slate-200">
            <div className="flex items-baseline gap-2.5">
              <span className="text-xs font-semibold text-slate-900">
                Word Files ({queue.length})
              </span>
              <span className="text-xs text-slate-500">
                Drag & drop .docx / .doc files or click Add Files
              </span>
            </div>

            <div className="flex items-center gap-2">
              <input
                ref={fileInputRef}
                type="file"
                multiple
                accept=".docx,.doc,.rtf"
                className="hidden"
                onChange={(e) => {
                  ingestFileList(e.target.files);
                  e.target.value = '';
                }}
              />
              <button
                type="button"
                disabled={isRunning}
                onClick={() => fileInputRef.current?.click()}
                className="inline-flex items-center gap-1.5 px-2.5 py-1 text-xs font-medium text-slate-700 bg-slate-50 border border-slate-300 rounded-md hover:bg-slate-100 disabled:opacity-50 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
              >
                <Plus className="w-3.5 h-3.5" />
                Add Files
              </button>
            </div>
          </div>

          {queue.length === 0 ? (
            <div className="py-12 text-center space-y-2">
              <Upload className="w-6 h-6 mx-auto text-slate-400" />
              <p className="text-sm font-semibold text-slate-800">
                Drop your Word files or folders here
              </p>
              <p className="text-xs text-slate-500">
                Supports .docx, .doc, and .rtf. Subfolders are scanned automatically.
              </p>
            </div>
          ) : (
            <div className="mt-2 max-h-56 overflow-y-auto">
              <table className="w-full text-left border-collapse">
                <thead>
                  <tr className="border-b border-slate-200 text-xs font-semibold text-slate-600">
                    <th className="py-2 pr-3">Document</th>
                    <th className="py-2 pr-3">Subfolder</th>
                    <th className="py-2 pr-3 text-right">Size</th>
                    <th className="py-2 text-right">Status</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100 text-xs">
                  {queue.map((row) => (
                    <tr key={row.id} className="hover:bg-slate-50">
                      <td className="py-2 pr-3 font-medium text-slate-900">{row.name}</td>
                      <td className="py-2 pr-3 font-mono text-slate-500">
                        {row.subdir || '—'}
                      </td>
                      <td className="py-2 pr-3 text-right font-mono tabular-nums text-slate-500">
                        {formatBytes(row.sizeBytes)}
                      </td>
                      <td className="py-2 text-right font-mono tabular-nums">
                        {row.status === 'Queued' && (
                          <span className="text-slate-500">Queued</span>
                        )}
                        {row.status === 'Converting' && (
                          <span className="text-orange-700 font-medium">Converting...</span>
                        )}
                        {row.status === 'Done' && (
                          <span className="text-emerald-700 font-medium">
                            Done ({row.durationMs} ms)
                          </span>
                        )}
                        {row.status === 'Skipped' && (
                          <span className="text-amber-700 font-medium">Skipped</span>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      </div>

      {/* Bottom Footer Bar */}
      <div className="flex flex-wrap items-center justify-between gap-4 px-5 py-3 bg-white border-t border-slate-200">
        <div className="flex-1 min-w-[240px] max-w-md space-y-1.5">
          <div className="flex items-center justify-between text-xs text-slate-600">
            <span className="truncate">{banner}</span>
            <span className="font-mono tabular-nums text-slate-500 shrink-0 ml-2">
              {completedCount} / {queue.length}
            </span>
          </div>
          <div className="h-2 w-full bg-slate-200 rounded-full overflow-hidden">
            <div
              className="h-full bg-orange-700 transition-all duration-150"
              style={{ width: `${progressPct}%` }}
            />
          </div>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          <button
            type="button"
            disabled={isRunning || queue.length === 0}
            onClick={() => {
              setQueue([]);
              setBanner('Queue cleared. Drop Word files to begin.');
            }}
            className="inline-flex items-center gap-1.5 px-3 py-2 text-xs font-medium text-slate-700 bg-white border border-slate-300 rounded-md hover:bg-slate-50 disabled:opacity-50 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
          >
            <RotateCcw className="w-3.5 h-3.5" />
            Clear Queue
          </button>

          {isRunning ? (
            <button
              type="button"
              onClick={() => {
                cancelRef.current = true;
              }}
              className="inline-flex items-center gap-1.5 px-4 py-2 text-xs font-semibold text-white bg-slate-800 rounded-md hover:bg-slate-900 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
            >
              <Square className="w-3.5 h-3.5" />
              Cancel
            </button>
          ) : (
            <button
              type="button"
              disabled={queue.length === 0 || outputDir.trim().length === 0}
              onClick={runSimulatedBatch}
              className="inline-flex items-center gap-1.5 px-4 py-2 text-xs font-semibold text-white bg-orange-700 rounded-md hover:bg-orange-800 disabled:bg-slate-300 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
            >
              <Play className="w-3.5 h-3.5" />
              Convert to PDF
            </button>
          )}
        </div>
      </div>
    </div>
  );
};
