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
  //
  // An image set in a known store also gets a third button, which opens
  // punctum-ui on that set in solo mode, judging one picture at a time
  // (goodlux, 2026-11-25). punctum-ui is its own app on its own port.
  //
  // Solo is little use on one set, where most pictures are good and the
  // answer is nearly always yes; duel makes the judge choose. So there are
  // two: `solo` and `duel` (goodlux, 2026-11-27).
  interface Props {
    text: string
    /** The Pan class of the thing named, to offer its address as well. */
    type?: 'Image' | 'ImageSet' | 'Video' | 'VideoSet'
    /** The store (org/store) the thing lives in; with an image set, offers punctum. */
    store?: string | null
  }
  let { text, type, store = null }: Props = $props()
  const iri = $derived(type ? `<pan/${type}/${text}>` : null)
  const PUNCTUM_UI = 'http://127.0.0.1:8883/'
  const punctum = (format: 'solo' | 'duel') =>
    `${PUNCTUM_UI}?${new URLSearchParams({ store: store ?? '', set: text, format, go: '1' })}`
  const judgeable = $derived(type === 'ImageSet' && !!store)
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
  >{#if iri}<button class="copy iri" class:done={done === iri} onclick={(e) => copy(e, iri)} title="copy {iri}" tabindex="-1">{done === iri ? 'copied' : 'iri'}</button>{/if}{#if judgeable}<a class="copy punctum" href={punctum('solo')} target="punctum-ui" rel="noopener" onclick={(e) => e.stopPropagation()} title="judge {text} in punctum, one picture at a time: yes or no" tabindex="-1">solo</a
    ><a class="copy punctum" href={punctum('duel')} target="punctum-ui" rel="noopener" onclick={(e) => e.stopPropagation()} title="judge {text} in punctum, two pictures at a time: which one" tabindex="-1">duel</a>{/if}</span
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
  .iri, .punctum { border-left: 0; }
  .punctum { text-decoration: none; display: inline-flex; align-items: center; }
  .copy:hover:not(:disabled) { color: var(--ink); background: var(--paper-tint); border-color: var(--ink-faint); }
  .copy.done { color: var(--live); border-color: var(--live); }
</style>
