<script lang="ts">
  // A small button that puts a name on the clipboard. Names that are also
  // buttons (a set in a list) cannot be selected with the mouse, and a set's
  // name is exactly what gets pasted into a conversation (goodlux,
  // 2026-11-13).
  //
  // Beside it, where the thing has a Pan address, a second button copies
  // that: <pan/Image/x>, <pan/ImageSet/x>, <pan/Video/x>, <pan/VideoSet/x>.
  // The bare name is short to read; the address says what kind of thing it
  // is, which is what an agent reading a chat needs (goodlux, 2026-11-17).
  interface Props {
    text: string
    /** The Pan class of the thing named, to offer its address as well. */
    type?: 'Image' | 'ImageSet' | 'Video' | 'VideoSet'
  }
  let { text, type }: Props = $props()
  const iri = $derived(type ? `<pan/${type}/${text}>` : null)
  let done = $state<string | null>(null)
  async function copy(e: MouseEvent, text: string) {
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
    done = text
    setTimeout(() => (done = null), 1200)
  }
</script>

<span class="pair"
  ><button class="copy" class:done={done === text} onclick={(e) => copy(e, text)} title="copy {text}" tabindex="-1">{done === text ? 'copied' : 'copy'}</button
  >{#if iri}<button class="copy iri" class:done={done === iri} onclick={(e) => copy(e, iri)} title="copy {iri}" tabindex="-1">{done === iri ? 'copied' : 'iri'}</button>{/if}</span
>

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
  .pair { display: inline-flex; flex-shrink: 0; }
  .iri { border-left: 0; }
  .copy:hover:not(:disabled) { color: var(--ink); background: var(--paper-tint); border-color: var(--ink-faint); }
  .copy.done { color: var(--live); border-color: var(--live); }
</style>
