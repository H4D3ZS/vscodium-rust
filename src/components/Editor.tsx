import React, { useCallback, useEffect, useRef } from 'react';
import MonacoEditor from '@monaco-editor/react';
import type { OnMount, OnChange } from '@monaco-editor/react';
import { useStore } from '../store';
import { FileJson, Database } from 'lucide-react';
import InlineEditOverlay from './InlineEditOverlay';
import Breadcrumbs from './Breadcrumbs';
import MarkdownPreview from './MarkdownPreview';
import BrandedWelcomeScreen from './BrandedWelcomeScreen';
import PredictiveEditOverlay from './PredictiveEditOverlay';
import { invoke, listen } from '../tauri_bridge';
import { ensureLanguageServerForFile } from '../application/lsp/bootstrapLanguageServer';
import { isMarkdownPath } from '../lib/markdown';
import {
    syncDocumentChanged,
    syncDocumentClosed,
    syncDocumentOpened,
    getLspLanguageId as extHostLanguageId,
} from '../application/extensions/extHostDocumentSync';
import {
    extHostCompletions,
    extHostDefinition,
    extHostHover,
    mapExtCompletionItems,
    mapExtDefinitionToMonaco,
    mapExtHoverToMonaco,
} from '../application/extensions/extHostProviders';

// Map file extension → LSP language id
function getLspLanguageId(path: string): string {
    const ext = path.split('.').pop()?.toLowerCase() ?? '';
    const map: Record<string, string> = {
        rs: 'rust', ts: 'typescript', tsx: 'typescriptreact',
        js: 'javascript', jsx: 'javascriptreact', py: 'python',
        go: 'go', java: 'java', c: 'c', cpp: 'cpp', cs: 'csharp',
        json: 'json', md: 'markdown', toml: 'toml', yaml: 'yaml', yml: 'yaml',
        prisma: 'prisma', vue: 'vue', svelte: 'svelte', graphql: 'graphql', gql: 'graphql',
        rb: 'ruby', php: 'php', lua: 'lua', zig: 'zig', ex: 'elixir', exs: 'elixir',
        tf: 'terraform', hcl: 'terraform', dart: 'dart', kt: 'kotlin', kts: 'kotlin',
        sh: 'shellscript', bash: 'shellscript', zsh: 'shellscript',
    };
    return map[ext] ?? 'plaintext';
}

// Convert LSP URI (file:///...) to a path string
function uriToPath(uri: string): string {
    return uri.replace(/^file:\/\/\//, '').replace(/^file:\/\//, '');
}

// file path → file:// URI
function pathToUri(path: string): string {
    if (path.includes('://')) return path;
    const normalized = path.replace(/\\/g, '/');
    return normalized.startsWith('/')? `file://${normalized}`: `file:///${normalized}`;
}

const CTRL_S = 2048 | 49;    // KeyMod.CtrlCmd | KeyCode.KeyS
const CTRL_I = 2048 | 40;    // KeyMod.CtrlCmd | KeyCode.KeyI
const CTRL_K = 2048 | 41;    // KeyMod.CtrlCmd | KeyCode.KeyK  (Cursor inline edit)
const CTRL_L = 2048 | 42;    // KeyMod.CtrlCmd | KeyCode.KeyL  (Cursor chat with selection)
const CTRL_D = 2048 | 33;    // KeyMod.CtrlCmd | KeyCode.KeyD  (multi-cursor: add next occurrence)
const CTRL_ALT_B = 2048 | 512 | 32; // CtrlCmd+Alt+B  (git blame toggle)
const ALT_LEFT = 512 | 15;   // KeyMod.Alt | KeyCode.LeftArrow
const ALT_RIGHT = 512 | 17;  // KeyMod.Alt | KeyCode.RightArrow

interface EditorProps {
    tabId?: string; // if provided, override activeTabId (for split pane)
}

const Editor: React.FC<EditorProps> = React.memo(({ tabId: forcedTabId }) => {
    const activeRoot = useStore(state => state.activeRoot);
    const activeTabId = useStore(state => state.activeTabId);
    const tabs = useStore(state => state.tabs);
    const updateTabContent = useStore(state => state.updateTabContent);
    const saveActiveFile = useStore(state => state.saveActiveFile);
    const theme = useStore(state => state.theme);
    const editorWordWrap = useStore(state => state.editorWordWrap);
    const setTheme = useStore(state => state.setTheme);
    const setActiveEditorPath = useStore(state => state.setActiveEditorPath);
    const setVisualLabData = useStore(state => state.setVisualLabData);
    const toggleVisualLab = useStore(state => state.toggleVisualLab);
    const isGitBlameVisible = useStore(state => (state as any).isGitBlameVisible ?? false);
    const toggleGitBlame = useStore(state => (state as any).toggleGitBlame);
    const isMarkdownPreviewOpen = useStore(state => (state as any).isMarkdownPreviewOpen ?? false);
    const toggleMarkdownPreview = useStore(state => (state as any).toggleMarkdownPreview);
    const setVisualLabMode = useStore(state => state.setVisualLabMode);
    const debugBreakpoints = useStore(state => state.debugBreakpoints);

    const [isInlineEditOpen, setIsInlineEditOpen] = React.useState(false);
    const [inlineEditPosition, setInlineEditPosition] = React.useState({ top: 0, left: 0 });
    const [inlineEditSelection, setInlineEditSelection] = React.useState<{ text: string; startLine: number; endLine: number } | null>(null);

    const effectiveTabId = forcedTabId ?? activeTabId;
    const activeTab = tabs.find(t => t.id === effectiveTabId) ?? null;

    const editorRef = useRef<any>(null);
    const activeTabPathRef = useRef<string | undefined>(undefined);
    useEffect(() => {
        activeTabPathRef.current = activeTab?.path ?? undefined;
    }, [activeTab?.path]);
    const bpDecorationsRef = useRef<any>(null);
    const autoSaveTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
    const extHostChangeTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
    const agentEditClearTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
    const prevTabPathsRef = useRef<Set<string>>(new Set());

    // Sync open documents to the VS Code extension host
    useEffect(() => {
        if (!activeTab?.path || activeTab.path.startsWith('vscode://')) return;
        void syncDocumentOpened(
            activeTab.path,
            activeTab.content,
            activeTab.language || extHostLanguageId(activeTab.path),
        );
    }, [activeTab?.path]);

    useEffect(() => {
        if (!activeTab?.path || activeTab.path.startsWith('vscode://')) return;
        if (extHostChangeTimer.current) clearTimeout(extHostChangeTimer.current);
        extHostChangeTimer.current = setTimeout(() => {
            void syncDocumentChanged(activeTab.path, activeTab.content);
        }, 250);
        return () => {
            if (extHostChangeTimer.current) clearTimeout(extHostChangeTimer.current);
        };
    }, [activeTab?.content, activeTab?.path]);

    useEffect(() => {
        const current = new Set(tabs.map((t) => t.path).filter(Boolean));
        for (const path of prevTabPathsRef.current) {
            if (!current.has(path)) void syncDocumentClosed(path);
        }
        prevTabPathsRef.current = current;
    }, [tabs]);

    // Update active editor path in store whenever tab changes (only for primary pane)
    useEffect(() => {
        if (!forcedTabId && activeTab?.path) {
            setActiveEditorPath(activeTab.path);
        }
    }, [effectiveTabId, activeTab?.path, setActiveEditorPath, forcedTabId]);

    // Sync breakpoint glyphs in the gutter for the active file
    useEffect(() => {
        const editor = editorRef.current;
        const path = activeTab?.path;
        if (!editor || !path || path.startsWith('vscode://')) return;

        import('monaco-editor').then((monaco) => {
            const bps = debugBreakpoints.filter((b) => b.path === path && b.enabled);
            const decorations = bps.map((b) => {
                const kind = b.logMessage
                    ? { cls: 'codicon codicon-debug-breakpoint-log', label: `Logpoint: ${b.logMessage}` }
                    : (b.condition || b.hitCondition)
                        ? { cls: 'codicon codicon-debug-breakpoint-conditional', label: `Conditional breakpoint${b.condition ? `: ${b.condition}` : ''}${b.hitCondition ? ` (hit ${b.hitCondition})` : ''}` }
                        : { cls: 'codicon codicon-debug-breakpoint', label: `Breakpoint (line ${b.line})` };
                return {
                    range: new monaco.Range(b.line, 1, b.line, 1),
                    options: {
                        isWholeLine: true,
                        glyphMarginClassName: kind.cls,
                        glyphMarginHoverMessage: { value: kind.label },
                    },
                };
            });
            if (!bpDecorationsRef.current) {
                bpDecorationsRef.current = editor.createDecorationsCollection(decorations);
            } else {
                bpDecorationsRef.current.set(decorations);
            }
        }).catch(console.error);
    }, [activeTab?.path, debugBreakpoints]);

    // Hard cap on active Monaco models to bound RAM (~5MB each). VS Code keeps a
    // similar LRU; we go tighter on low-end (≤4GB) machines to stay lean.
    // Model cap effect REMOVED — disposing models causes files to disappear.
    // Monaco manages its own memory and handles model lifecycle internally.
    // The old cap (6/12 models) would dispose models when too many files were
    // open, causing the "file opens then disappears" bug.

    const handleMount: OnMount = useCallback((editor, monaco) => {
        editorRef.current = editor;
        // Kill Monaco's built-in TS/JS language service before any model is
        // attached — the IDE's own LSP already supplies completions, hover and
        // diagnostics, so ts.worker would only duplicate them at large cost.
        void import('./editor/MonacoProviders').then(({ disableMonacoBuiltinLanguageService }) =>
            disableMonacoBuiltinLanguageService(monaco),
        );
        (window as any).monaco = monaco;
        // Expose the live Monaco instance globally so the title-bar menus
        // (Edit / Selection / Go: Undo, Copy, Find, Select All, …) and command
        // palette can drive it. Without this, every editor-backed menu item was
        // a silent no-op. Keep it current on focus + clear on dispose.
        (window as any).activeEditor = editor;
        editor.onDidFocusEditorText(() => { (window as any).activeEditor = editor; });
        editor.onDidDispose(() => { if ((window as any).activeEditor === editor) (window as any).activeEditor = null; });
        // Announce the live editor so add-on overlays (PredictiveEditOverlay,
        // future inline widgets) can attach onDidChangeModelContent listeners
        // without us having to thread the handle through React props.
        window.dispatchEvent(new CustomEvent('editor:registered', { detail: { editor, monaco } }));
        editor.addCommand(CTRL_S, () => saveActiveFile());

        // ── Tab to accept Ghost Text (inline AI completion) ────────────────
        editor.addCommand(monaco.KeyCode.Tab, () => {
            // Check if there's an inline completion to accept
            const inlineSuggestions = (editor as any).getInlineCompletions?.();
            if (inlineSuggestions && inlineSuggestions.items?.length > 0) {
                // Accept the first inline suggestion
                editor.trigger('source', 'editor.action.inlineCompletions.accept', null);
                return;
            }
            // Otherwise, let Tab do its normal thing
            return false;
        });

        // Shared logic: open inline edit with selection context
        const openInlineEdit = () => {
            const position = editor.getPosition();
            const selection = editor.getSelection();
            let selText = '';
            let startLine = position?.lineNumber ?? 1;
            let endLine = position?.lineNumber ?? 1;
            if (selection && !selection.isEmpty()) {
                selText = editor.getModel()?.getValueInRange(selection) || '';
                startLine = selection.startLineNumber;
                endLine = selection.endLineNumber;
            } else if (position) {
                // Default: grab 10 lines around cursor
                const model = editor.getModel();
                startLine = Math.max(1, position.lineNumber - 3);
                endLine = Math.min(model?.getLineCount() ?? position.lineNumber, position.lineNumber + 6);
                selText = model?.getValueInRange({
                    startLineNumber: startLine, startColumn: 1,
                    endLineNumber: endLine, endColumn: model.getLineMaxColumn(endLine),
                }) || '';
            }
            setInlineEditSelection({ text: selText, startLine, endLine });
            if (position) {
                const pixelCoords = editor.getScrolledVisiblePosition(position);
                if (pixelCoords) {
                    setInlineEditPosition({ top: pixelCoords.top + 20, left: pixelCoords.left });
                }
            }
            setIsInlineEditOpen(true);
        };

        // Alt+Left/Right = tab history navigation
        editor.addCommand(ALT_LEFT, () => useStore.getState().navigateBack?.());
        editor.addCommand(ALT_RIGHT, () => useStore.getState().navigateForward?.());

        // Ctrl+D = add next occurrence to selection (multi-cursor)
        editor.addCommand(CTRL_D, () => {
            editor.trigger('keyboard', 'editor.action.addSelectionToNextFindMatch', null);
        });

        // Ctrl+Alt+B = toggle git blame gutter
        editor.addCommand(CTRL_ALT_B, () => {
            (useStore.getState() as any).toggleGitBlame?.();
        });

        // F9 = toggle breakpoint on current line
        editor.addCommand(monaco.KeyCode.F9, () => {
            const path = useStore.getState().activeEditorPath
                || useStore.getState().tabs.find((t) => t.id === useStore.getState().activeTabId)?.path;
            const line = editor.getPosition()?.lineNumber;
            if (path && line && !path.startsWith('vscode://')) {
                useStore.getState().toggleBreakpoint(path, line);
            }
        });

        // Shift+F9 = conditional breakpoint / logpoint (VS Code: "Edit Breakpoint")
        editor.addCommand(monaco.KeyMod.Shift | monaco.KeyCode.F9, () => {
            const path = useStore.getState().activeEditorPath
                || useStore.getState().tabs.find((t) => t.id === useStore.getState().activeTabId)?.path;
            const line = editor.getPosition()?.lineNumber;
            if (!path || !line || path.startsWith('vscode://')) return;
            const cur = useStore.getState().debugBreakpoints.find((b) => b.path === path && b.line === line);
            const condition = window.prompt(
                `Breakpoint @ line ${line}\nCondition (expression, blank = none):`,
                cur?.condition || '',
            );
            if (condition === null) return; // cancelled
            const hitCondition = window.prompt(
                'Hit count (e.g. >5, %3, =10 — blank = none):',
                cur?.hitCondition || '',
            ) ?? '';
            const logMessage = window.prompt(
                'Log message — makes it a LOGPOINT that prints instead of stopping.\nUse {expr} for values. Blank = normal breakpoint:',
                cur?.logMessage || '',
            ) ?? '';
            useStore.getState().editBreakpoint(path, line, { condition, hitCondition, logMessage });
        });

        // Gutter click toggles breakpoint (VS Code parity)
        editor.onMouseDown((e) => {
            const t = monaco.editor.MouseTargetType;
            if (e.target.type !== t.GUTTER_GLYPH_MARGIN && e.target.type !== t.GUTTER_LINE_NUMBERS) return;
            const line = e.target.position?.lineNumber;
            const path = useStore.getState().activeEditorPath
                || useStore.getState().tabs.find((tab) => tab.id === useStore.getState().activeTabId)?.path;
            if (line && path && !path.startsWith('vscode://')) {
                useStore.getState().toggleBreakpoint(path, line);
            }
        });

        // Track cursor position → emit for breadcrumb symbol context and StatusBar
        editor.onDidChangeCursorPosition((e) => {
            const selection = editor.getSelection();
            const selectionLength = selection && !selection.isEmpty()
? editor.getModel()?.getValueInRange(selection)?.length ?? 0
: 0;
            window.dispatchEvent(new CustomEvent('editor:cursor-position', {
                detail: { line: e.position.lineNumber, column: e.position.column, selectionLength }
            }));
        });

        // StatusBar: Go to line
        const gotoHandler = (ev: Event) => {
            const { line } = (ev as CustomEvent).detail ?? {};
            if (typeof line === 'number') {
                editor.revealLineInCenter(line);
                editor.setPosition({ lineNumber: line, column: 1 });
                editor.focus();
            }
        };
        window.addEventListener('editor:goto-line', gotoHandler);

        // StatusBar: Set indentation
        const indentHandler = (ev: Event) => {
            const { insertSpaces } = (ev as CustomEvent).detail ?? {};
            editor.getModel()?.updateOptions({ insertSpaces });
        };
        window.addEventListener('editor:set-indent', indentHandler);

        const tabSizeHandler = (ev: Event) => {
            const { size } = (ev as CustomEvent).detail ?? {};
            if (typeof size === 'number') editor.getModel()?.updateOptions({ tabSize: size });
        };
        window.addEventListener('editor:set-tab-size', tabSizeHandler);

        editor.onDidDispose(() => {
            window.removeEventListener('editor:goto-line', gotoHandler);
            window.removeEventListener('editor:set-indent', indentHandler);
            window.removeEventListener('editor:set-tab-size', tabSizeHandler);
        });

        // Ctrl+K = Cursor-style inline edit (primary binding)
        editor.addCommand(CTRL_K, openInlineEdit);
        // Ctrl+I = legacy binding, same action
        editor.addCommand(CTRL_I, openInlineEdit);

        // Ctrl+L = send selected code to chat (like Cursor)
        editor.addCommand(CTRL_L, () => {
            const selection = editor.getSelection();
            const selText = selection && !selection.isEmpty()
? editor.getModel()?.getValueInRange(selection) || ''
: editor.getModel()?.getValue() || '';
            if (selText) {
                const store = useStore.getState();
                store.attachFile?.({
                    id: `sel-${Date.now()}`,
                    type: 'file' as any,
                    name: `${activeTab?.path?.split(/[/\\]/).pop() ?? 'selection'} (selected)`,
                    path: activeTab?.path ?? '',
                    data: selText,
                });
                // Open right sidebar if closed
                if (!store.isRightSidebarOpen) store.toggleRightSidebar?.();
            }
        });

        editor.addAction({
            id: 'agent.diagnose',
            label: 'Diagnose with Agent',
            contextMenuGroupId: 'navigation',
            contextMenuOrder: 1.5,
            run: (ed) => {
                const pos = ed.getPosition();
                if (!pos) return;
                const model = ed.getModel();
                if (!model) return;
                
                // Get the global monaco object
                import('monaco-editor').then(monaco => {
                    const markers = monaco.editor.getModelMarkers({ resource: model.uri });
                    const marker = markers.find(m => m.startLineNumber <= pos.lineNumber && m.endLineNumber >= pos.lineNumber);
                    if (marker) {
                        const markerRange = {
                            startLineNumber: marker.startLineNumber,
                            startColumn: marker.startColumn,
                            endLineNumber: marker.endLineNumber,
                            endColumn: marker.endColumn
                        };
                        const text = model.getValueInRange(markerRange);
                        const prompt = `Diagnose and fix this error: "${marker.message}" on line ${marker.startLineNumber} in ${activeTab?.path}\n\nCode context:\n\`\`\`\n${text}\n\`\`\``;
                        useStore.getState().runBackgroundAgent(prompt).catch(console.error);
                    } else {
                        // Fallback if no specific marker under cursor: just diagnose the line
                        const text = model.getLineContent(pos.lineNumber);
                        const prompt = `Diagnose potential issues on line ${pos.lineNumber} in ${activeTab?.path}\n\nCode context:\n\`\`\`\n${text}\n\`\`\``;
                        useStore.getState().runBackgroundAgent(prompt).catch(console.error);
                    }
                });
            }
        });
    }, [saveActiveFile]);

    const handleChange: OnChange = useCallback((value, ev) => {
        if (!ev || ev.isFlush) return;
        if (effectiveTabId && value !== undefined) {
            updateTabContent(effectiveTabId, value);
            // Auto-save only when the user enabled afterDelay mode.
            let autoSaveMode = 'off';
            try { autoSaveMode = localStorage.getItem('settings.autoSave') || 'off'; } catch { /* ignore */ }
            if (autoSaveTimer.current) clearTimeout(autoSaveTimer.current);
            if (autoSaveMode === 'afterDelay') {
                autoSaveTimer.current = setTimeout(() => {
                    useStore.getState().saveActiveFile();
                }, 1000);
            }
        }
    }, [effectiveTabId, updateTabContent]);

    const pendingChanges = useStore(state => state.pendingChanges);
    const focusedHunkId = useStore(state => state.focusedHunkId);
    const activeFilePendingChange = pendingChanges.find(c => c.path === activeTab?.path);

    // Composer review: Alt+J/K focuses a pending change — open its file automatically.
    useEffect(() => {
        if (!focusedHunkId) return;
        const change = pendingChanges.find((c) => c.id === focusedHunkId);
        if (change && change.path !== activeTab?.path) {
            void useStore.getState().openFile(change.path);
        }
    }, [focusedHunkId, pendingChanges, activeTab?.path]);

    // When theme changes in store, ensure it's applied correctly to monaco instance
    useEffect(() => {
        import('@monaco-editor/react').then(({ loader }) => {
            loader.init().then(monaco => {
                if (theme) {
                    try {
                        // Check if it's a custom theme name
                        if (theme.startsWith('vscode-theme-')) {
                            // If registration is known to be successful (or at least attempted), apply it.
                            // Monaco might throw if the theme name doesn't exist yet.
                            monaco.editor.setTheme(theme);
                        } else {
                            monaco.editor.setTheme(theme);
                        }
                    } catch (e) {
                        console.warn("[Editor] Custom theme not ready, falling back to vs-dark");
                        monaco.editor.setTheme('vs-dark');
                    }
                }
            });
        });
    }, [theme]);



    // LSP: resolve correct server per file and notify did_open on tab switch
    const lspVersionRef = useRef<Record<string, number>>({});
    useEffect(() => {
        if (!activeTab?.path || !activeRoot) return;
        const langId = getLspLanguageId(activeTab.path);
        const ver = (lspVersionRef.current[activeTab.path] ?? 0) + 1;
        lspVersionRef.current[activeTab.path] = ver;
        void ensureLanguageServerForFile({
            root: activeRoot,
            path: activeTab.path,
            languageId: langId,
            version: ver,
            text: activeTab.content ?? '',
        });
    }, [effectiveTabId, activeTab?.path, activeRoot]);

    // LSP: notify did_change when content changes (debounced 300 ms)
    const lspChangeTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

    // Cleanup timers on unmount to prevent stale callbacks and OOM
    useEffect(() => {
        return () => {
            if (autoSaveTimer.current) clearTimeout(autoSaveTimer.current);
            if (lspChangeTimer.current) clearTimeout(lspChangeTimer.current);
            if (agentEditClearTimerRef.current) clearTimeout(agentEditClearTimerRef.current);
        };
    }, []);

    // LSP Provider & Action Registrations
    useEffect(() => {
        const editor = editorRef.current;
        if (!editor || !activeTab?.path) return;

        let active = true;
        const disposables: { dispose: () => void }[] = [];

        import('monaco-editor').then(monaco => {
            if (!active) return;
            const lang = activeTab.language || 'plaintext';
            const getFileUri = (model: any) => decodeURIComponent(model.uri.toString());

            // LSP kind → Monaco CompletionItemKind
            const lspKindToMonaco = (k: number) => {
                const map: Record<number, number> = {
                    1: 17, 2: 0, 3: 1, 4: 2, 5: 3, 6: 4, 7: 6, 8: 7, 9: 8,
                    10: 9, 12: 11, 13: 12, 14: 13, 15: 14, 16: 15, 17: 16, 18: 17, 25: 24,
                };
                return map[k] ?? 9;
            };

            // ── Completion (Intellisense) ──────────────────────────────────
            const completionDisposable = monaco.languages.registerCompletionItemProvider(lang, {
                triggerCharacters: ['.', ':', '(', '<', '"', "'", '/', '@', '#'],
                provideCompletionItems: async (model, position) => {
                    try {
                        const fileUri = getFileUri(model);
                        const res = await invoke<any>('lsp_completion', {
                            uri: fileUri,
                            line: position.lineNumber - 1,
                            character: position.column - 1,
                        });
                        const word = model.getWordUntilPosition(position);
                        const range = {
                            startLineNumber: position.lineNumber,
                            endLineNumber: position.lineNumber,
                            startColumn: word.startColumn,
                            endColumn: word.endColumn,
                        };
                        const lspSuggestions = (res?.items ?? []).map((item: any) => ({
                            label: item.label,
                            kind: lspKindToMonaco(item.kind ?? 1),
                            insertText: item.insertText ?? item.textEdit?.newText ?? item.label,
                            insertTextRules: item.insertTextFormat === 2? 4: 0,
                            detail: item.detail ?? '',
                            documentation: { value: item.documentation?.value ?? item.documentation ?? '' },
                            sortText: item.sortText ?? item.label,
                            filterText: item.filterText ?? item.label,
                            preselect: item.preselect ?? false,
                            range,
                        }));
                        const extItems = await extHostCompletions(
                            fileUri,
                            uriToPath(fileUri),
                            lang,
                            model.getValue(),
                            position.lineNumber - 1,
                            position.column - 1,
                        );
                        return {
                            suggestions: [
                                ...lspSuggestions,
                                ...mapExtCompletionItems(extItems, range),
                            ],
                            incomplete: false,
                        };
                    } catch { return { suggestions: [] }; }
                },
            });
            disposables.push(completionDisposable);

            // ── Hover (doc on mouseover) ───────────────────────────────────
            const hoverDisposable = monaco.languages.registerHoverProvider(lang, {
                provideHover: async (model, position) => {
                    try {
                        const fileUri = getFileUri(model);
                        const res = await invoke<any>('lsp_hover', {
                            uri: fileUri,
                            line: position.lineNumber - 1,
                            character: position.column - 1,
                        });
                        if (res) {
                            const raw = res.contents ?? res;
                            const contents = Array.isArray(raw)? raw: [raw];
                            const mdParts = contents.map((c: any) => ({
                                value: typeof c === 'string'? c: (c.value ?? String(c)),
                            }));
                            if (mdParts.length && mdParts[0].value) {
                                const range = res.range? {
                                    startLineNumber: res.range.start.line + 1,
                                    startColumn: res.range.start.character + 1,
                                    endLineNumber: res.range.end.line + 1,
                                    endColumn: res.range.end.character + 1,
                                }: undefined;
                                return { contents: mdParts, range };
                            }
                        }
                        const extHover = await extHostHover(
                            fileUri,
                            lang,
                            model.getValue(),
                            position.lineNumber - 1,
                            position.column - 1,
                        );
                        return mapExtHoverToMonaco(extHover, monaco);
                    } catch { return null; }
                },
            });
            disposables.push(hoverDisposable);

            // ── Go To Definition ───────────────────────────────────────────
            const definitionDisposable = monaco.languages.registerDefinitionProvider(lang, {
                provideDefinition: async (model, position) => {
                    try {
                        const fileUri = getFileUri(model);
                        const res = await invoke<any>('lsp_goto_definition', {
                            uri: fileUri,
                            line: position.lineNumber - 1,
                            character: position.column - 1,
                        });
                        if (res) {
                            const locs = Array.isArray(res)? res: [res];
                            return locs.map((loc: any) => {
                                const locUri = loc.uri ?? loc.targetUri ?? '';
                                const r = loc.range ?? loc.targetSelectionRange ?? {};
                                return {
                                    uri: monaco.Uri.parse(locUri.startsWith('file:')? locUri: `file:///${locUri.replace(/\\/g, '/')}`),
                                    range: {
                                        startLineNumber: (r.start?.line ?? 0) + 1,
                                        startColumn: (r.start?.character ?? 0) + 1,
                                        endLineNumber: (r.end?.line ?? 0) + 1,
                                        endColumn: (r.end?.character ?? 0) + 1,
                                    },
                                };
                            });
                        }
                        const extDef = await extHostDefinition(
                            fileUri,
                            lang,
                            model.getValue(),
                            position.lineNumber - 1,
                            position.column - 1,
                        );
                        return mapExtDefinitionToMonaco(extDef, monaco);
                    } catch { return []; }
                },
            });
            disposables.push(definitionDisposable);

            // ── Find All References ────────────────────────────────────────
            const referencesDisposable = monaco.languages.registerReferenceProvider(lang, {
                provideReferences: async (model, position) => {
                    try {
                        const fileUri = getFileUri(model);
                        const res = await invoke<any[]>('lsp_find_references', {
                            uri: fileUri,
                            line: position.lineNumber - 1,
                            character: position.column - 1,
                        });
                        if (!res) return [];
                        return res.map((ref: any) => ({
                            uri: monaco.Uri.parse(ref.uri.startsWith('file:')? ref.uri: `file:///${ref.uri.replace(/\\/g, '/')}`),
                            range: {
                                startLineNumber: (ref.range?.start?.line ?? 0) + 1,
                                startColumn: (ref.range?.start?.character ?? 0) + 1,
                                endLineNumber: (ref.range?.end?.line ?? 0) + 1,
                                endColumn: (ref.range?.end?.character ?? 0) + 1,
                            },
                        }));
                    } catch { return []; }
                },
            });
            disposables.push(referencesDisposable);

            // ── Rename Symbol (F2) ─────────────────────────────────────────
            const renameDisposable = monaco.languages.registerRenameProvider(lang, {
                provideRenameEdits: async (model, position, newName) => {
                    try {
                        const fileUri = getFileUri(model);
                        const res = await invoke<any>('lsp_rename_symbol', {
                            uri: fileUri,
                            line: position.lineNumber - 1,
                            character: position.column - 1,
                            newName,
                        });
                        if (!res) return null;
                        const edits: any[] = [];
                        if (res.documentChanges) {
                            for (const dc of res.documentChanges) {
                                const dcUri = monaco.Uri.parse(dc.textDocument?.uri ?? dc.uri ?? '');
                                for (const e of (dc.edits ?? [])) {
                                    edits.push({
                                        resource: dcUri, textEdit: {
                                            range: {
                                                startLineNumber: (e.range.start.line ?? 0) + 1,
                                                startColumn: (e.range.start.character ?? 0) + 1,
                                                endLineNumber: (e.range.end.line ?? 0) + 1,
                                                endColumn: (e.range.end.character ?? 0) + 1,
                                            },
                                            text: e.newText,
                                        }
                                    });
                                }
                            }
                        } else if (res.changes) {
                            for (const [u, fileEdits] of Object.entries(res.changes as Record<string, any[]>)) {
                                const dcUri = monaco.Uri.parse(u);
                                for (const e of fileEdits) {
                                    edits.push({
                                        resource: dcUri, textEdit: {
                                            range: {
                                                startLineNumber: (e.range.start.line ?? 0) + 1,
                                                startColumn: (e.range.start.character ?? 0) + 1,
                                                endLineNumber: (e.range.end.line ?? 0) + 1,
                                                endColumn: (e.range.end.character ?? 0) + 1,
                                            },
                                            text: e.newText,
                                        }
                                    });
                                }
                            }
                        }
                        return { edits };
                    } catch { return null; }
                },
            });
            disposables.push(renameDisposable);

            // ── Ghost Text / Inline Completions (Tab to accept) ────────────
            let inlineTimer: any = null;
            const inlineDisposable = monaco.languages.registerInlineCompletionsProvider(lang, {
                provideInlineCompletions: async (model, position, _ctx, token) => {
                    const st = (window as any).useStore?.getState?.() || {};
                    const autocompleteOn = st.tabPredictionEnabled !== false
                        && st.voidGlobalSettings?.enableAutocomplete !== false;
                    if (!autocompleteOn) return { items: [] };

                    if (inlineTimer) clearTimeout(inlineTimer);
                    const suggestion = await new Promise<string | null>(resolve => {
                        inlineTimer = setTimeout(async () => {
                            if (token.isCancellationRequested) return resolve(null);
                            const textBefore = model.getValueInRange({
                                startLineNumber: Math.max(1, position.lineNumber - 40),
                                startColumn: 1,
                                endLineNumber: position.lineNumber,
                                endColumn: position.column,
                            });
                            const textAfter = model.getValueInRange({
                                startLineNumber: position.lineNumber,
                                startColumn: position.column,
                                endLineNumber: Math.min(model.getLineCount(), position.lineNumber + 15),
                                endColumn: model.getLineMaxColumn(Math.min(model.getLineCount(), position.lineNumber + 15)),
                            });
                            if (textBefore.trim().length < 3) return resolve(null);
                            const acSel = st.modelSelectionOfFeature?.['Autocomplete'];
                            try {
                                const res = await invoke<string>('ai_inline_complete', {
                                    prefix: textBefore,
                                    suffix: textAfter,
                                    language: lang,
                                    filePath: uriToPath(getFileUri(model)),
                                    ...(acSel?.modelName? { model: acSel.modelName, provider: acSel.providerName }: {}),
                                });
                                resolve(res ?? null);
                            } catch { resolve(null); }
                        }, 600);
                    });
                    if (!suggestion?.trim() || token.isCancellationRequested) return { items: [] };
                    return {
                        items: [{
                            insertText: suggestion,
                            range: new monaco.Range(position.lineNumber, position.column, position.lineNumber, position.column),
                        }],
                    };
                },
                handleItemDidShow: () => { },
                disposeInlineCompletions: () => { if (inlineTimer) clearTimeout(inlineTimer); },
            });
            disposables.push(inlineDisposable);

            // ── Code Lens ────────────────────────────────────────────────
            const codeLensDisposable = monaco.languages.registerCodeLensProvider(lang, {
                provideCodeLenses: async (model) => {
                    try {
                        const fileUri = getFileUri(model);
                        const res = await invoke<any>('lsp_code_lens', { uri: fileUri });
                        if (!res || !Array.isArray(res)) return { lenses: [], dispose: () => { } };
                        const lenses = res.map((cl: any) => ({
                            range: {
                                startLineNumber: (cl.range?.start?.line ?? 0) + 1,
                                startColumn: (cl.range?.start?.character ?? 0) + 1,
                                endLineNumber: (cl.range?.end?.line ?? 0) + 1,
                                endColumn: (cl.range?.end?.character ?? 0) + 1,
                            },
                            command: cl.command? {
                                id: cl.command.command || '',
                                title: cl.command.title || '',
                                arguments: cl.command.arguments,
                            }: { id: '', title: cl.data?.toString() ?? '' },
                        }));
                        return { lenses, dispose: () => { } };
                    } catch { return { lenses: [], dispose: () => { } }; }
                },
                resolveCodeLens: (_, codeLens) => Promise.resolve(codeLens),
            });
            disposables.push(codeLensDisposable);

            // ── Format Document (Shift+Alt+F) ────────────────────────────
            const formatDisposable = monaco.languages.registerDocumentFormattingEditProvider(lang, {
                provideDocumentFormattingEdits: async (model) => {
                    try {
                        const fileUri = getFileUri(model);
                        const res = await invoke<any[]>('lsp_format_document', { uri: fileUri });
                        if (!Array.isArray(res)) return [];
                        return res.map((edit: any) => ({
                            range: {
                                startLineNumber: (edit.range?.start?.line ?? 0) + 1,
                                startColumn: (edit.range?.start?.character ?? 0) + 1,
                                endLineNumber: (edit.range?.end?.line ?? 0) + 1,
                                endColumn: (edit.range?.end?.character ?? 0) + 1,
                            },
                            text: edit.newText ?? '',
                        }));
                    } catch { return []; }
                },
            });
            disposables.push(formatDisposable);

            // ── Code Actions Lightbulb (Ctrl+.) ───────────────────────────────
            const codeActionDisposable = monaco.languages.registerCodeActionProvider(lang, {
                provideCodeActions: async (model, range) => {
                    const markers = monaco.editor.getModelMarkers({ resource: model.uri })
                        .filter((m: any) => m.severity >= 4);
                    if (!markers.length) return { actions: [], dispose: () => {} };
                    
                    const actions = markers.slice(0, 5).map((m: any) => ({
                        title: m.message.slice(0, 100),
                        id: 'airi-fix-' + m.startLineNumber,
                        edit: null,
                        command: {
                            id: 'airi-fix-command',
                            title: ' Fix with AI',
                            arguments: [{ resource: model.uri, marker: m }],
                        },
                    }));
                    return { actions, dispose: () => {} };
                },
            });
            disposables.push(codeActionDisposable);

            // ── Editor Actions ───────────────────────────────────────────────
            const fixAction = editor.addAction({
                id: 'airi-fix-with-ai',
                label: ' Fix with AIRI',
                contextMenuGroupId: 'navigation',
                contextMenuOrder: 0.5,
                run: async (ed) => {
                    const pos = ed.getPosition();
                    const model = ed.getModel();
                    if (!pos || !model) return;
                    const markers = (monaco.editor.getModelMarkers({ resource: model.uri }))
                        .filter((m: any) => m.severity >= 4);
                    const errMsg = markers.length
? markers.map((m: any) => `Line ${m.startLineNumber}: [${m.source}] ${m.message}`).join('\n')
: `Code at line ${pos.lineNumber}`;
                    const code = model.getValue();
                    const store = (window as any).useStore?.getState?.();
                    if (!store) return;
                    store.addAgentMessage('user', `[Fix with AIRI]\n${errMsg}`);
                    store.addAgentMessage('assistant', '');
                    store.setIsAgentThinking(true);
                    store.setActivePanelTab?.('TERMINAL');
                    import('../agent').then(({ sendAgentMessage }) => {
                        sendAgentMessage(
                            `Fix the following issues in \`${uriToPath(getFileUri(model))}\`:\n\n${errMsg}\n\nFile content (${code.split('\n').length} lines):\n\`\`\`${lang}\n${code.slice(0, 8000)}\n\`\`\`\n\nUse search_replace_edit or patch_file_content to apply the fix directly. Do not just describe it.`,
                            () => { }
                        ).finally(() => store.setIsAgentThinking(false));
                    });
                },
            });
            disposables.push(fixAction);

            const agentSlashAction = (id: string, label: string, command: string, order: number) =>
                editor.addAction({
                    id,
                    label,
                    contextMenuGroupId: 'airi-slash',
                    contextMenuOrder: order,
                    run: (ed) => {
                        const selection = ed.getSelection();
                        const model = ed.getModel();
                        const selText = selection && !selection.isEmpty() && model
? model.getValueInRange(selection)
: model?.getValue()?.slice(0, 4000) ?? '';
                        const filePath = model? uriToPath(getFileUri(model)): '';
                        const store = (window as any).useStore?.getState?.();
                        if (!store) return;
                        const prompt = `${command}\n\nFile: \`${filePath}\`\n\`\`\`${lang}\n${selText}\n\`\`\``;
                        store.addAgentMessage('user', prompt);
                        store.addAgentMessage('assistant', '');
                        store.setIsAgentThinking(true);
                        if (!store.isRightSidebarOpen) store.toggleRightSidebar?.();
                        import('../agent').then(({ sendAgentMessage }) => {
                            sendAgentMessage(prompt).finally(() => store.setIsAgentThinking(false));
                        });
                    },
                });

            disposables.push(agentSlashAction('airi.explain', ' /explain — Explain this code', '/explain the following code in detail', 1));
            disposables.push(agentSlashAction('airi.refactor', ' /refactor — Refactor this code', '/refactor the following code for clarity and performance', 2));
            disposables.push(agentSlashAction('airi.test', ' /test — Generate tests', '/test generate comprehensive unit tests for the following code', 3));
            disposables.push(agentSlashAction('airi.document', ' /document — Add documentation', '/document add inline documentation to the following code', 4));
        });

        return () => {
            active = false;
            disposables.forEach(d => {
                try { d.dispose(); } catch {}
            });
        };
    }, [activeTab?.path, activeTab?.language]);

    // Security lens: live per-line vuln detection. Runs the DeepHat-backed
    // distiller heuristics on the current buffer and paints Monaco markers under
    // the 'security-lens' owner (separate from LSP so they coexist). Beyond-Cursor
    // moat — no native as-you-type security overlay exists in Cursor.
    const runSecurityLens = useCallback((value: string, path: string) => {
        invoke<any>('security_lens_scan', { content: value })
            .then(res => {
                const findings = res?.findings ?? [];
                import('monaco-editor').then(monaco => {
                    const targetPath = path.replace(/\\/g, '/');
                    const model = monaco.editor.getModels().find(m =>
                        m.uri.path.replace(/^\//, '').replace(/\\/g, '/') === targetPath);
                    if (!model) return;
                    const sevMap: Record<string, number> = { CRITICAL: 8, HIGH: 8, MEDIUM: 4, LOW: 2 };
                    const markers = findings.map((f: any) => {
                        const lineLen = model.getLineMaxColumn(Math.min(f.line, model.getLineCount()));
                        return {
                            severity: sevMap[f.severity] ?? 4,
                            message: `[${f.severity}] ${f.message}${f.cwe? ` (${f.cwe})`: ''}`,
                            startLineNumber: f.line,
                            startColumn: (f.column ?? 0) + 1,
                            endLineNumber: f.line,
                            endColumn: lineLen,
                            source: 'security-lens',
                            code: f.category,
                        };
                    });
                    monaco.editor.setModelMarkers(model, 'security-lens', markers);
                });
            })
            .catch(() => { });
    }, []);

    const handleChangeLsp = useCallback((value: string | undefined) => {
        if (!activeTab?.path || value === undefined) return;
        if (lspChangeTimer.current) clearTimeout(lspChangeTimer.current);
        const path = activeTab.path;
        lspChangeTimer.current = setTimeout(() => {
            const uri = pathToUri(path);
            const ver = (lspVersionRef.current[uri] ?? 0) + 1;
            lspVersionRef.current[uri] = ver;
            invoke('lsp_did_change', { uri, version: ver, text: value }).catch(() => { });
            runSecurityLens(value, path);
        }, 300);
    }, [activeTab?.path, runSecurityLens]);

    // Initial security-lens pass when a file opens (before the first edit).
    useEffect(() => {
        if (!activeTab?.path || activeTab.content === undefined) return;
        const t = setTimeout(() => runSecurityLens(activeTab.content ?? '', activeTab.path), 400);
        return () => clearTimeout(t);
    }, [activeTab?.path, runSecurityLens]);

    // Jump-to-line: listen for custom events from SearchView / SymbolOutline
    useEffect(() => {
        const handler = (e: Event) => {
            const { path, line, column } = (e as CustomEvent).detail;
            if (!editorRef.current) return;
            if (path && activeTab?.path && path !== activeTab.path) return;
            editorRef.current.revealLineInCenter(line);
            editorRef.current.setPosition({ lineNumber: line, column: column ?? 1 });
            editorRef.current.focus();
        };
        window.addEventListener('editor:jump-to-line', handler);
        return () => window.removeEventListener('editor:jump-to-line', handler);
    }, [activeTab?.path]);

    // LSP: listen for publishDiagnostics → Monaco markers + Problems panel store
    useEffect(() => {
        const unlisten = listen('lsp-diagnostics', (event) => {
            const { uri, diagnostics } = event.payload;
            // Push to Problems panel store
            useStore.getState().setDiagnosticsForUri(uri, diagnostics);
            import('monaco-editor').then(monaco => {
                const models = monaco.editor.getModels();
                const targetPath = uriToPath(uri);
                const model = models.find(m => {
                    const mp = m.uri.path.replace(/^\//, '').replace(/\\/g, '/');
                    return mp === targetPath.replace(/\\/g, '/') || m.uri.toString() === uri;
                });
                if (!model) return;
                const severityMap: Record<number, number> = { 1: 8, 2: 4, 3: 2, 4: 1 };
                const markers = diagnostics.map((d: any) => ({
                    severity: severityMap[d.severity ?? 1] ?? 8,
                    message: d.message ?? '',
                    startLineNumber: (d.range?.start?.line ?? 0) + 1,
                    startColumn: (d.range?.start?.character ?? 0) + 1,
                    endLineNumber: (d.range?.end?.line ?? 0) + 1,
                    endColumn: (d.range?.end?.character ?? 0) + 1,
                    source: d.source ?? 'lsp',
                    code: d.code?.toString() ?? '',
                }));
                monaco.editor.setModelMarkers(model, 'lsp', markers);
            });
        });
        return () => { unlisten.then(f => f()); };
    }, []);

    // Agent "hands" indicator (Windsurf-style): show animated gutter decoration
    // on the file the agent is currently editing.
    const agentEditDecorationsRef = useRef<string[]>([]);
    useEffect(() => {
        const unlistenAgent = listen('agent_editing_file', (event: any) => {
            const { path: editingPath } = event.payload ?? {};
            if (!editorRef.current) return;
            const editor = editorRef.current;
            const model = editor.getModel();
            if (!model) return;
            // Only decorate if this editor's file matches what the agent is editing
            const currentPath = model.uri.path.replace(/^\//, '').replace(/\//g, '\\');
            const normalizedEditing = (editingPath as string ?? '').replace(/\//g, '\\');
            if (!currentPath.toLowerCase().endsWith(normalizedEditing.toLowerCase()) &&
                !normalizedEditing.toLowerCase().endsWith(currentPath.toLowerCase())) return;
            import('monaco-editor').then(monaco => {
                // Place a full-line highlight decoration on line 1 as a "writing" indicator.
                // It will be cleared 3s after the last event.
                agentEditDecorationsRef.current = editor.deltaDecorations(
                    agentEditDecorationsRef.current,
                    [{
                        range: new monaco.Range(1, 1, 1, 1),
                        options: {
                            isWholeLine: true,
                            linesDecorationsClassName: 'agent-editing-gutter',
                            className: 'agent-editing-line',
                        },
                    }]
                );
                // Auto-clear after 3s of no new events — track ref for cleanup
                if (agentEditClearTimerRef.current) clearTimeout(agentEditClearTimerRef.current);
                agentEditClearTimerRef.current = setTimeout(() => {
                    agentEditClearTimerRef.current = null;
                    if (editorRef.current && agentEditDecorationsRef.current.length) {
                        agentEditDecorationsRef.current = editorRef.current.deltaDecorations(
                            agentEditDecorationsRef.current, []
                        );
                    }
                }, 3000);
            });
        });
        return () => { unlistenAgent.then(f => f()); };
    }, []);

    // ── Cursor-style per-hunk gutter diff decorations + accept/reject ─────
    // Computes line-level hunks, renders gutter decorations, and registers
    // context-menu actions so each hunk can be accepted/rejected individually.
    const diffDecorationsRef = useRef<string[]>([]);
    const hunkDataRef = useRef<Array<{ startLine: number; endLine: number; type: 'added' | 'removed'; newContent: string; oldContent: string }>>([]);
    const hunkActionDisposablesRef = useRef<any[]>([]);

    useEffect(() => {
        if (!editorRef.current) return;
        const editor = editorRef.current;

        // Clear old decorations and actions
        if (diffDecorationsRef.current.length) {
            diffDecorationsRef.current = editor.deltaDecorations(diffDecorationsRef.current, []);
        }
        hunkActionDisposablesRef.current.forEach(d => d?.dispose?.());
        hunkActionDisposablesRef.current = [];
        hunkDataRef.current = [];

        if (!activeFilePendingChange) return;

        const oldText = activeFilePendingChange.originalContent ?? activeFilePendingChange.oldContent ?? '';
        const newText = activeFilePendingChange.newContent ?? activeFilePendingChange.proposedContent ?? '';
        if (!oldText || !newText || oldText === newText) return;

        import('monaco-editor').then(monaco => {
            import('diff').then(({ diffLines }) => {
                const hunks = diffLines(oldText, newText);
                const decorations: any[] = [];
                const hunkData: typeof hunkDataRef.current = [];
                let newLine = 1;
                let oldLine = 1;

                // Group consecutive added/removed hunks into logical hunks
                for (let i = 0; i < hunks.length; i++) {
                    const hunk = hunks[i];
                    const count = hunk.count ?? 1;

                    if (hunk.added) {
                        const startLine = newLine;
                        for (let j = 0; j < count; j++) {
                            decorations.push({
                                range: new monaco.Range(newLine + j, 1, newLine + j, 1),
                                options: {
                                    isWholeLine: true,
                                    className: 'agent-diff-added-line',
                                    linesDecorationsClassName: 'agent-diff-added-gutter',
                                    glyphMarginHoverMessage: { value: `**Added line**— right-click to accept/reject this hunk` },
                                },
                            });
                        }
                        hunkData.push({ startLine, endLine: newLine + count - 1, type: 'added', newContent: hunk.value, oldContent: '' });
                        newLine += count;
                    } else if (hunk.removed) {
                        decorations.push({
                            range: new monaco.Range(Math.max(1, newLine - 1), 1, Math.max(1, newLine - 1), 1),
                            options: {
                                linesDecorationsClassName: 'agent-diff-deleted-gutter',
                                glyphMarginHoverMessage: { value: `**Deleted ${count} line(s)**— right-click to accept/reject` },
                            },
                        });
                        hunkData.push({ startLine: Math.max(1, newLine - 1), endLine: Math.max(1, newLine - 1), type: 'removed', newContent: '', oldContent: hunk.value });
                        // Removed lines don't exist in new file — don't advance newLine
                    } else {
                        newLine += count;
                        oldLine += count;
                    }
                }

                hunkDataRef.current = hunkData;

                if (decorations.length > 0) {
                    diffDecorationsRef.current = editor.deltaDecorations(
                        diffDecorationsRef.current,
                        decorations
                    );
                }

                // Register context-menu actions for per-hunk accept/reject
                const acceptAction = editor.addAction({
                    id: 'agent-diff-accept-hunk',
                    label: ' Accept this hunk',
                    contextMenuGroupId: 'agent-diff',
                    contextMenuOrder: 0,
                    precondition: null,
                    run: async (ed) => {
                        const line = ed.getPosition()?.lineNumber ?? 1;
                        if (!activeFilePendingChange) return;
                        const { computeDiffBlocks } = await import('../domain/editor/DiffService');
                        const oldText = activeFilePendingChange.originalContent ?? activeFilePendingChange.oldContent ?? '';
                        const newText = activeFilePendingChange.newContent ?? activeFilePendingChange.proposedContent ?? '';
                        const block = computeDiffBlocks(oldText, newText).find(
                            (b) => line >= b.newStartLine && line <= b.newEndLine,
                        );
                        if (block) {
                            const { acceptHunk } = await import('../application/editor/acceptHunk');
                            await acceptHunk(activeFilePendingChange.id, block.id);
                        }
                    },
                });

                const rejectAction = editor.addAction({
                    id: 'agent-diff-reject-hunk',
                    label: ' Reject this hunk',
                    contextMenuGroupId: 'agent-diff',
                    contextMenuOrder: 1,
                    precondition: null,
                    run: async (ed) => {
                        const line = ed.getPosition()?.lineNumber ?? 1;
                        if (!activeFilePendingChange) return;
                        const { computeDiffBlocks } = await import('../domain/editor/DiffService');
                        const oldText = activeFilePendingChange.originalContent ?? activeFilePendingChange.oldContent ?? '';
                        const newText = activeFilePendingChange.newContent ?? activeFilePendingChange.proposedContent ?? '';
                        const block = computeDiffBlocks(oldText, newText).find(
                            (b) => line >= b.newStartLine && line <= b.newEndLine,
                        );
                        if (block) {
                            useStore.getState().rejectHunk(activeFilePendingChange.id, block.id);
                            const updated = useStore.getState().pendingChanges.find((c) => c.id === activeFilePendingChange.id);
                            if (updated?.newContent && ed.getModel()) {
                                ed.getModel()!.setValue(updated.newContent);
                            }
                        }
                    },
                });

                hunkActionDisposablesRef.current = [acceptAction, rejectAction];
            });
        });
    }, [activeFilePendingChange]);

    // Git blame — show "author · date · summary" as ghost text on the cursor line (GitLens style)
    const blameDataRef = useRef<string[]>([]);
    const blameDecorationsRef = useRef<string[]>([]);
    useEffect(() => {
        if (!activeTab?.path) return;
        const root = useStore.getState().activeRoot ?? '';
        invoke<string[]>('git_blame', { path: root, filePath: activeTab.path })
            .then(lines => { blameDataRef.current = lines ?? []; })
            .catch(() => { blameDataRef.current = []; });
    }, [activeTab?.path]);

    useEffect(() => {
        if (!editorRef.current) return;
        const editor = editorRef.current;
        // Clear decorations when blame is toggled off
        if (!isGitBlameVisible) {
            import('monaco-editor').then(() => {
                if (editorRef.current && blameDecorationsRef.current.length) {
                    blameDecorationsRef.current = editorRef.current.deltaDecorations(blameDecorationsRef.current, []);
                }
            });
            return;
        }
        const disposable = editor.onDidChangeCursorPosition((e: any) => {
            const line = e.position.lineNumber;
            const entry = blameDataRef.current[line - 1];
            import('monaco-editor').then(monaco => {
                if (!editorRef.current) return;
                const [, author, date, summary] = (entry ?? '').split('|');
                const newDecorations = (!author || author === 'Not Committed Yet')? []: [{
                    range: new monaco.Range(line, 1, line, 1),
                    options: {
                        isWholeLine: true,
                        after: {
                            content: `  ${author} · ${date} · ${summary ?? ''}`,
                            inlineClassName: 'git-blame-ghost',
                        },
                    },
                }];
                blameDecorationsRef.current = editorRef.current.deltaDecorations(
                    blameDecorationsRef.current,
                    newDecorations
                );
            });
        });
        return () => disposable.dispose();
    }, [isGitBlameVisible]);

    // Git gutter decorations — green added, blue modified, red deleted
    const gitDecorationsRef = useRef<string[]>([]);
    const refreshGitGutter = useCallback(() => {
        if (!editorRef.current || !activeTab?.path) return;
        invoke<{ added: number[]; modified: number[]; deleted: number[]; new_file: boolean }>(
            'get_git_file_hunks', { path: activeTab.path }
        ).then(hunks => {
            import('monaco-editor').then(monaco => {
                const editor = editorRef.current;
                if (!editor) return;
                const decorations: any[] = [
                    ...hunks.added.map((line: number) => ({
                        range: new monaco.Range(line, 1, line, 1),
                        options: { isWholeLine: false, linesDecorationsClassName: 'git-gutter-added' },
                    })),
                    ...hunks.modified.map((line: number) => ({
                        range: new monaco.Range(line, 1, line, 1),
                        options: { isWholeLine: false, linesDecorationsClassName: 'git-gutter-modified' },
                    })),
                    ...hunks.deleted.map((line: number) => ({
                        range: new monaco.Range(line, 1, line, 1),
                        options: { isWholeLine: false, linesDecorationsClassName: 'git-gutter-deleted' },
                    })),
                ];
                gitDecorationsRef.current = editor.deltaDecorations(
                    gitDecorationsRef.current,
                    decorations
                );
            });
        }).catch(() => { });
    }, [activeTab?.path]);

    useEffect(() => {
        refreshGitGutter();
        const unlisten = listen('file-changed', (event: any) => {
            if (event.payload?.path === activeTabPathRef.current) {
                refreshGitGutter();
            }
        });
        return () => { unlisten.then(f => f()); };
    }, [refreshGitGutter]);

    if (!activeTab) {
        return (
            <div style={{
                height: '100%', width: '100%',
                position: 'relative',
                background: 'var(--vscode-editor-background)',
                overflow: 'hidden',
            }}>
                <BrandedWelcomeScreen compact />
            </div>
        );
    }

    return (
        <div style={{ position: 'relative', height: '100%', width: '100%', display: 'flex', flexDirection: 'column' }}>
            {/* Breadcrumbs — file path + LSP symbol trail. We render it
                above the Monaco editor so it stays anchored regardless of
                editor scrolling. The component reads the active path from
                the store and the cursor line from a CustomEvent the Monaco
                onDidChangeCursorPosition handler already emits. */}
            <Breadcrumbs />
            <div style={{ flex: 1, display: 'flex', minHeight: 0, position: 'relative' }}>
              <div style={{ flex: 1, minWidth: 0, position: 'relative' }}>
                <MonacoEditor
                    height="100%"
                    width="100%"
                    theme={theme}
                    path={pathToUri(activeTab.path)}
                    language={activeTab.language}
                    value={activeFilePendingChange? activeFilePendingChange.newContent: activeTab.content}
                    onMount={handleMount}
                    onChange={(value, ev) => {
                        if (!ev || ev.isFlush) return;
                        handleChange(value, ev);
                        handleChangeLsp(value);
                    }}
                loading={<div className="editor-loading" style={{ background: 'var(--vscode-editor-background)', color: 'var(--vscode-editor-foreground)', height: '100%', display: 'flex', alignItems: 'center', justifyContent: 'center', fontSize: '12px', opacity: 0.5 }}>Loading IDE Editor Assets...</div>}
                options={{
                    fontSize: 13,
                    fontFamily: 'var(--font-mono)',
                    lineNumbers: 'on',
                    lineNumbersMinChars: 3,
                    glyphMargin: !activeTab?.isLargePaged,
                    folding: !activeTab?.isLargePaged,
                    lineDecorationsWidth: 10,
                    minimap: { enabled: false },
                    scrollBeyondLastLine: false,
                    wordWrap: activeTab?.isLargePaged? 'off': (editorWordWrap? 'on': 'off'),
                    tabSize: 4,
                    insertSpaces: true,
                    automaticLayout: true,
                    renderWhitespace: 'selection',
                    smoothScrolling: !activeTab?.isLargePaged,
                    cursorBlinking: 'smooth',
                    cursorSmoothCaretAnimation: activeTab?.isLargePaged? 'off': 'on',
                    bracketPairColorization: { enabled: !activeTab?.isLargePaged },
                    stickyScroll: { enabled: !activeTab?.isLargePaged },
                    codeLens: !activeTab?.isLargePaged,
                    largeFileOptimizations: activeTab?.isLargePaged === true,
                    inlineSuggest: { enabled: !activeTab?.isLargePaged, mode: 'subwordSmart', keepOnBlur: true },
                }}
            />

            {/* Visual Lab Quick Action */}
            {(activeTab.language === 'json' || activeTab.path.endsWith('.json') || activeTab.path.endsWith('.sql') || activeTab.path.endsWith('.mongodb')) && (
                <button
                    onClick={() => {
                        setVisualLabData(activeTab.content);
                        const mode = activeTab.path.endsWith('.sql')? 'erd': 'json';
                        setVisualLabMode(mode);
                        toggleVisualLab(true);
                    }}
                    style={{
                        position: 'absolute',
                        top: '10px',
                        right: '40px',
                        zIndex: 100,
                        background: activeTab.path.endsWith('.sql')? 'rgba(16, 185, 129, 0.15)': 'rgba(168, 85, 247, 0.15)',
                        border: `1px solid ${activeTab.path.endsWith('.sql')? 'rgba(16, 185, 129, 0.3)': 'rgba(168, 85, 247, 0.3)'}`,
                        borderRadius: '6px',
                        color: activeTab.path.endsWith('.sql')? '#10b981': '#c084fc',
                        padding: '4px 10px',
                        fontSize: '11px',
                        fontWeight: 600,
                        display: 'flex',
                        alignItems: 'center',
                        gap: '6px',
                        cursor: 'pointer',
                        backdropFilter: 'blur(4px)',
                        transition: 'all 0.2s'
                    }}
                    onMouseEnter={(e) => {
                        e.currentTarget.style.background = activeTab.path.endsWith('.sql')? 'rgba(16, 185, 129, 0.25)': 'rgba(168, 85, 247, 0.25)';
                        e.currentTarget.style.borderColor = activeTab.path.endsWith('.sql')? 'rgba(16, 185, 129, 0.5)': 'rgba(168, 85, 247, 0.5)';
                    }}
                    onMouseLeave={(e) => {
                        e.currentTarget.style.background = activeTab.path.endsWith('.sql')? 'rgba(16, 185, 129, 0.15)': 'rgba(168, 85, 247, 0.15)';
                        e.currentTarget.style.borderColor = activeTab.path.endsWith('.sql')? 'rgba(16, 185, 129, 0.3)': 'rgba(168, 85, 247, 0.3)';
                    }}
                >
                    {activeTab.path.endsWith('.sql')? <Database size={12} />: <FileJson size={12} />}
                    {activeTab.path.endsWith('.sql')? 'Visualize Schema': 'Visualize Content'}
                </button>
            )}

            {isMarkdownPath(activeTab.path) && (
                <button
                    onClick={() => toggleMarkdownPreview?.()}
                    title="Open Preview to the Side (Ctrl+Shift+V)"
                    style={{
                        position: 'absolute',
                        top: '10px',
                        right: '40px',
                        zIndex: 100,
                        background: isMarkdownPreviewOpen? 'rgba(56, 189, 248, 0.2)': 'rgba(255,255,255,0.06)',
                        border: `1px solid ${isMarkdownPreviewOpen? 'rgba(56, 189, 248, 0.45)': 'rgba(255,255,255,0.12)'}`,
                        borderRadius: '6px',
                        color: isMarkdownPreviewOpen? '#38bdf8': 'inherit',
                        padding: '4px 10px',
                        fontSize: '11px',
                        fontWeight: 600,
                        display: 'flex',
                        alignItems: 'center',
                        gap: '6px',
                        cursor: 'pointer',
                        backdropFilter: 'blur(4px)',
                    }}
                >
                    <i className="codicon codicon-open-preview" style={{ fontFamily: 'codicon', fontStyle: 'normal' }} />
                    Preview
                </button>
            )}

            {activeFilePendingChange && (
                <>
                    <div style={{
                        position: 'absolute',
                        top: '40px',
                        left: '50%',
                        transform: 'translateX(-50%)',
                        zIndex: 2000,
                        display: 'flex',
                        alignItems: 'center',
                        gap: '16px',
                        padding: '8px 14px',
                        borderRadius: '2px',
                        background: 'var(--vscode-editorWidget-background, #252526)',
                        border: '1px solid var(--vscode-editorWidget-border, #454545)',
                        boxShadow: '0 2px 8px rgba(0, 0, 0, 0.35)',
                        color: 'var(--vscode-editor-foreground, #cccccc)',
                        fontSize: '12px',
                        fontFamily: 'var(--font-ui, sans-serif)',
                        animation: 'bannerSlideIn 0.2s ease-out'
                    }}>
                        <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
                            <i className="codicon codicon-diff" style={{ fontFamily: 'codicon', fontStyle: 'normal', fontSize: '14px', opacity: 0.85 }} />
                            <span style={{ fontWeight: 500 }}>
                                Agent edits for <span style={{ fontWeight: 600 }}>{activeTab?.filename}</span> — review below
                            </span>
                        </div>
                        <div style={{ display: 'flex', gap: '8px', alignItems: 'center' }}>
                            <button
                                onClick={async () => {
                                    await useStore.getState().acceptPendingChange(activeFilePendingChange.id);
                                }}
                                style={{
                                    display: 'flex',
                                    alignItems: 'center',
                                    gap: '6px',
                                    padding: '6px 14px',
                                    borderRadius: '6px',
                                    border: 'none',
                                    background: 'var(--vscode-button-background, #0e639c)',
                                    color: 'var(--vscode-button-foreground, #fff)',
                                    fontSize: '11px',
                                    fontWeight: 600,
                                    cursor: 'pointer',
                                    transition: 'opacity 0.15s',
                                }}
                                onMouseEnter={(e) => { e.currentTarget.style.opacity = '0.9'; }}
                                onMouseLeave={(e) => { e.currentTarget.style.opacity = '1'; }}
                            >
                                 Accept Changes
                            </button>
                            <button
                                onClick={() => {
                                    useStore.getState().rejectPendingChange(activeFilePendingChange.id);
                                }}
                                style={{
                                    display: 'flex',
                                    alignItems: 'center',
                                    gap: '6px',
                                    padding: '6px 14px',
                                    borderRadius: '6px',
                                    border: '1px solid var(--vscode-inputValidation-errorBorder, #be1100)',
                                    background: 'transparent',
                                    color: 'var(--vscode-errorForeground, #f48771)',
                                    fontSize: '11px',
                                    fontWeight: 600,
                                    cursor: 'pointer',
                                }}
                            >
                                 Reject Changes
                            </button>
                        </div>
                        <style>{`
                            @keyframes bannerSlideIn {
                                from { transform: translate(-50%, -30px); opacity: 0; }
                                to { transform: translate(-50%, 0); opacity: 1; }
                            }
                        `}</style>
                    </div>
                </>
            )}

            {isInlineEditOpen && (
                <InlineEditOverlay
                    position={inlineEditPosition}
                    onClose={() => { setIsInlineEditOpen(false); setInlineEditSelection(null); }}
                    onSubmit={async (prompt) => {
                        setIsInlineEditOpen(false);
                        const sel = inlineEditSelection;
                        setInlineEditSelection(null);

                        const filePath = activeTab?.path || 'unknown';
                        const lang = activeTab?.language || 'unknown';
                        const selectedText = sel?.text || '';

                        // Fast path: bypass orchestrator, use ai_chat_fast directly
                        const fastPrompt = `You are a surgical AI editor.
Task: Modify the selected code based on the instruction.
Return ONLY the modified selected code. DO NOT wrap it in markdown block. DO NOT explain. DO NOT output the rest of the file.

File: ${filePath}
Language: ${lang}

Instruction: ${prompt}

Selected code to modify:
\`\`\`${lang}
${selectedText}
\`\`\`
`;

                        const store = useStore.getState();
                        store.setIsAgentThinking?.(true);

                        const qeSel = store.modelSelectionOfFeature?.['QuickEdit'];
                        const rawModel = qeSel?.modelName || store.agentModel || 'cyberifrit|cyberifrit/qwen3.6:35b';
                        const pipe = rawModel.indexOf('|');
                        const inlineProvider = qeSel?.providerName
                            || (pipe >= 0? rawModel.slice(0, pipe).toLowerCase(): 'cyberifrit');
                        const inlineModel = qeSel?.modelName
                            || (pipe >= 0? rawModel.slice(pipe + 1): rawModel);

                        try {
                            const { invoke } = await import('@tauri-apps/api/core');
                            
                            // Send fast inference request
                            let replacement = await invoke<string>('ai_chat_fast', {
                                request: {
                                    messages: [{ role: 'user', content: fastPrompt }],
                                    max_tokens: 4096,
                                    temperature: 0.1,
                                    provider: inlineProvider,
                                    model: inlineModel,
                                }
                            });
                            
                            // Clean up any markdown blocks if the model ignored instructions
                            if (replacement.startsWith('```')) {
                                const lines = replacement.split('\n');
                                if (lines[0].startsWith('```')) lines.shift();
                                if (lines[lines.length - 1].startsWith('```')) lines.pop();
                                replacement = lines.join('\n');
                            }

                            const oldContent = activeTab?.content || '';
                            const newContent = oldContent.replace(selectedText, replacement);

                            // Push to backend shadow workspace so it can be accepted/rejected
                            await invoke('propose_fast_edit', {
                                path: filePath,
                                newContent: newContent
                            });

                            // Tell frontend state to render DiffViewer
                            store.proposePendingChange({
                                path: filePath,
                                description: prompt,
                                oldContent: oldContent,
                                newContent: newContent,
                            });
                        } catch (error: any) {
                            store.updateLastAgentMessage(`**Error:**${error.message || error}`);
                        } finally {
                            store.setIsAgentThinking?.(false);
                        }
                    }}
                />
            )}
                {/* Cursor-style next-edit prediction. After the user
                    renames an identifier we surface remaining sites with
                    one-Tab apply. Mounted inside the editor pane so its
                    absolute positioning anchors to the editor, not the
                    full window. */}
                <PredictiveEditOverlay />
              </div>
              {/* Side-by-side markdown preview. The component returns null
                  unless the active file is .md and the toggle is on, so
                  the layout collapses cleanly for other file types. */}
              <MarkdownPreview />
            </div>
        </div>
    );
});

export default Editor;
