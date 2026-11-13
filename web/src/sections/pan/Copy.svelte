<script lang="ts">
  // A small button that puts a name on the clipboard. Names that are also
  // buttons (a set in a list) cannot be selected with the mouse, and a set's
  // name is exactly what gets pasted into a conversation (goodlux,
  // 2026-11-13).
  interface Props {
    text: string
  }
  let { text }: Props = $props()
  let done = $state(false)
  async function copy(e: MouseEvent) {
    e.stopPropagation()
    try {
      await navigator.clipboard.writeText(text)
    } catch {
      // Older browsers, or a page not allowed the clipboard.
      const t = document.createElement('textarea')
      t.value = text
      document.body.appendChild(t)
      t.select()
      document.execCommand('copy')
      t.remove()
    }
    done = true
    setTimeout(() => (done = false), 1200)
  }
</script>

<button class="copy" class:done onclick={copy} title="copy {text}" tabindex="-1">{done ? 'copied' : 'copy'}</button>

<style>
  .copy {
    border: 1px solid var(--rule-strong);
    background: none;
    color: var(--ink-faint);
    font-size: 0.62rem;
    padding: 0 0.3rem;
    line-height: 1.4;
    flex-shrink: 0;
  }
  .copy:hover:not(:disabled) { color: var(--ink); background: var(--paper-tint); border-color: var(--ink-faint); }
  .copy.done { color: var(--live); border-color: var(--live); }
</style>
