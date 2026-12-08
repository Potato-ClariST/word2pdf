import React, { useState } from 'react';
import { Check, Copy } from 'lucide-react';
import { BundleFile } from '../lib/rustProjectBundle';

interface CodeInspectorProps {
  files: BundleFile[];
}

export const CodeInspector: React.FC<CodeInspectorProps> = ({ files }) => {
  const [activePath, setActivePath] = useState(files[0]?.path ?? '');
  const [copied, setCopied] = useState(false);

  const activeFile = files.find((f) => f.path === activePath) ?? files[0];

  const handleCopy = async () => {
    if (!activeFile) return;
    await navigator.clipboard.writeText(activeFile.content);
    setCopied(true);
    setTimeout(() => setCopied(false), 1800);
  };

  if (!activeFile) return null;

  return (
    <div className="border border-slate-200 rounded-xl bg-white overflow-hidden">
      <div className="flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 bg-slate-50 border-b border-slate-200">
        <div className="flex flex-wrap items-center gap-1">
          {files.map((file) => {
            const isActive = file.path === activeFile.path;
            return (
              <button
                key={file.path}
                type="button"
                onClick={() => setActivePath(file.path)}
                className={`px-3 py-1.5 text-xs font-medium rounded-md transition-colors whitespace-nowrap shrink-0 cursor-pointer ${
                  isActive
                    ? 'bg-white text-slate-900 border border-slate-200 shadow-xs'
                    : 'text-slate-600 hover:text-slate-900 hover:bg-slate-100'
                }`}
              >
                {file.label}
              </button>
            );
          })}
        </div>

        <button
          type="button"
          onClick={handleCopy}
          className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium text-slate-700 bg-white border border-slate-200 rounded-md hover:bg-slate-100 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
        >
          {copied ? <Check className="w-3.5 h-3.5 text-emerald-700" /> : <Copy className="w-3.5 h-3.5" />}
          {copied ? 'Copied' : 'Copy File'}
        </button>
      </div>

      <div className="px-4 py-2 bg-slate-900 text-xs font-mono text-slate-400 border-b border-slate-800 flex items-center justify-between">
        <span>{activeFile.path}</span>
        <span className="tabular-nums">{activeFile.content.split('\n').length} lines</span>
      </div>

      <pre className="p-4 bg-slate-950 text-slate-100 text-xs font-mono leading-relaxed overflow-x-auto max-h-[540px] overflow-y-auto">
        <code>{activeFile.content}</code>
      </pre>
    </div>
  );
};
