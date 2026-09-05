<script lang="ts">
  import { api } from '../api.ts';

  let { doc = null, onchange, placeholder = 'Notes…' }:
    { doc?: unknown; onchange: (doc: unknown) => void; placeholder?: string } = $props();

  let host = $state<HTMLDivElement>();
  let editor: any = null;
  let saveTimer: ReturnType<typeof setTimeout>;

  // NOT `onMount(async …)`: an async callback returns a Promise, which Svelte cannot
  // use as a cleanup function, so the editor would never be destroyed. A sync effect
  // that kicks off async work and tears down explicitly is the only correct shape.
  $effect(() => {
    let disposed = false;
    void (async () => {
    // The editor is the heaviest thing in the app, so it is loaded only when a
    // detail popup actually opens — it never enters the initial bundle.
      const [{ Editor }, { default: StarterKit }, { default: Link }, { default: Placeholder },
             { ResizableImage }, { LinkCard }] = await Promise.all([
      import('@tiptap/core'),
      import('@tiptap/starter-kit'),
      import('@tiptap/extension-link'),
      import('@tiptap/extension-placeholder'),
      import('../editor/resizableImage.ts'),
      import('../editor/linkCard.ts'),
    ]);

    editor = new Editor({
      element: host!,
      content: (doc as any) ?? '',
      extensions: [
        // StarterKit brings the markdown input rules: #, ##, -, 1., >, ```, ---
        // and auto-continuing lists.
        StarterKit.configure({ link: false, heading: { levels: [1, 2, 3] } }),
        Link.configure({ autolink: true, openOnClick: true, linkOnPaste: true }),
        Placeholder.configure({ placeholder }),
        ResizableImage.configure({ inline: false, allowBase64: false }),
        LinkCard,
      ],
      editorProps: {
        handlePaste: (_view, event) => {
          const files = [...(event.clipboardData?.files ?? [])].filter(f => f.type.startsWith('image/'));
          if (!files.length) return false;
          event.preventDefault();
          files.forEach(upload);
          return true;
        },
        handleDrop: (_view, event: any) => {
          const files = [...(event.dataTransfer?.files ?? [])].filter((f: File) => f.type.startsWith('image/'));
          if (!files.length) return false;
          event.preventDefault();
          files.forEach(upload);
          return true;
        },
      },
      onUpdate: ({ editor }) => {
        clearTimeout(saveTimer);
        saveTimer = setTimeout(() => onchange(editor.getJSON()), 400);
      },
    });

      // the popup can close while the dynamic import is still in flight
      if (disposed) { editor.destroy(); editor = null; }
    })();

    return () => {
      disposed = true;
      clearTimeout(saveTimer);
      editor?.destroy();
      editor = null;
    };
  });

  async function upload(file: File) {
    try {
      const { url } = await api.upload(file);
      editor?.chain().focus().setImage({ src: url }).run();
    } catch { /* keep typing; the image simply doesn't land */ }
  }
</script>

<div class="editor" bind:this={host}></div>

<style>
  .editor { font-size: 13.5px; line-height: 1.5; }

  .editor :global(.tiptap) { outline: none; min-height: 96px; }
  .editor :global(.tiptap p) { margin: 0 0 .5em; }
  .editor :global(.tiptap h1) { font-size: 17px; font-weight: 600; margin: .8em 0 .3em; letter-spacing: -.01em; }
  .editor :global(.tiptap h2) { font-size: 15px; font-weight: 600; margin: .8em 0 .3em; }
  .editor :global(.tiptap h3) { font-size: 13.5px; font-weight: 600; margin: .8em 0 .3em; }
  .editor :global(.tiptap ul), .editor :global(.tiptap ol) { margin: 0 0 .5em; padding-left: 1.2em; }
  .editor :global(.tiptap li) { margin: .1em 0; }
  .editor :global(.tiptap blockquote) {
    margin: .5em 0; padding-left: .8em; border-left: 2px solid var(--rule); color: var(--ink-soft);
  }
  .editor :global(.tiptap pre) {
    background: var(--paper); border: 1px solid var(--rule); border-radius: 6px;
    padding: 8px 10px; overflow-x: auto; font-size: 12px;
  }
  .editor :global(.tiptap code) { font-size: .92em; }
  .editor :global(.tiptap hr) { border: 0; border-top: 1px solid var(--rule); margin: 1em 0; }
  .editor :global(.tiptap a) { color: var(--accent); text-underline-offset: 2px; }

  .editor :global(.tiptap p.is-editor-empty:first-child::before) {
    content: attr(data-placeholder);
    float: left; height: 0; pointer-events: none; color: var(--ink-faint);
  }

  .editor :global(.img-wrap) { position: relative; display: inline-block; max-width: 100%; }
  .editor :global(.img-wrap img) { max-width: 100%; border-radius: 6px; display: block; }
  .editor :global(.img-handle) {
    position: absolute; right: -4px; bottom: -4px;
    width: 12px; height: 12px; border-radius: 3px;
    background: var(--surface); border: 1.5px solid var(--accent);
    cursor: ew-resize; opacity: 0; transition: opacity var(--t-fast) var(--ease);
  }
  .editor :global(.img-wrap:hover .img-handle) { opacity: 1; }

  .editor :global(.link-card) {
    display: block; text-decoration: none; color: inherit;
    border: 1px solid var(--rule); border-radius: 8px;
    padding: 8px 10px; margin: .5em 0;
  }
  .editor :global(.link-card:hover) { border-color: var(--accent); }
  .editor :global(.lc-title) { display: block; font-weight: 500; font-size: 13px; }
  .editor :global(.lc-desc) {
    display: block; font-size: 12px; color: var(--ink-soft); margin-top: 2px;
    overflow: hidden; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical;
  }
  .editor :global(.lc-site) { display: block; font-size: 11px; color: var(--ink-faint); margin-top: 4px; }
</style>
