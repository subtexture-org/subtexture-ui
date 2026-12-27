<script lang="ts">
  // What each key does, at the foot of the left panel: someone new to the
  // section should not have to find it (per goodlux). It folds away
  // like any section, and remembers.
  import Section from './Section.svelte'
  interface Props {
    kind: 'photos' | 'videos'
  }
  let { kind }: Props = $props()
  const PHOTOS: [string[], string][] = [
    [['←', '→', '↑', '↓'], 'move'],
    [['Enter', 'Space'], 'full size / back'],
    [['G', 'Esc'], 'grid'],
    [['R', '\\'], 'a random image'],
    [['⇧R', '⇧\\'], 'back before the last R'],
    [['/'], 'search by words'],
    [['L'], 'more like this image'],
    [['1–5', '0'], 'stars / none'],
    [['⇧↑', '⇧↓'], 'flag toward pick / reject, through none'],
    [[',', '.'], 'the same'],
    [['P', 'X', 'U'], 'pick / reject / no flag'],
    [['⇧ + mark'], 'mark, then next'],
    [['=', '-'], 'bigger / smaller'],
    [['S'], 'SAM 3 regions on / off'],
    [['O'], 'pose skeletons on / off'],
    [['T'], 'render request and caption on / off'],
    [['⇧T'], 'colour its nouns, verbs, adjectives'],
    [['Tab', '⇧Tab'], 'hide side panels / all'],
  ]
  const VIDEOS: [string[], string][] = [
    [['←', '→', '↑', '↓'], 'move'],
    [['Enter'], 'play / back to the grid'],
    [['Space'], 'play; pause while playing'],
    [['←', '→'], 'previous / next clip, playing too'],
    [['G', 'Esc'], 'grid'],
    [['1–5', '0'], 'stars / none'],
    [['⇧↑', '⇧↓'], 'flag toward pick / reject, through none'],
    [[',', '.'], 'the same'],
    [['P', 'X', 'U'], 'pick / reject / no flag'],
    [['⇧ + mark'], 'mark, then next'],
    [['=', '-'], 'bigger / smaller'],
    [['T'], 'render prompt and description on / off'],
    [['⇧T'], 'colour its nouns, verbs, adjectives'],
    [['Tab', '⇧Tab'], 'hide side panels / all'],
  ]
  const rows = $derived(kind === 'videos' ? VIDEOS : PHOTOS)
</script>

<Section key="keys" title="keys">
  <table>
    <tbody>
      {#each rows as [keys, does] (does)}
        <tr><td>{#each keys as k (k)}<kbd>{k}</kbd> {/each}</td><td>{does}</td></tr>
      {/each}
    </tbody>
  </table>
  {#if kind === 'videos'}<p class="note">Hover over a clip to see it move.</p>{/if}
</Section>

<style>
  table { border-collapse: collapse; width: 100%; }
  td { font-size: 0.7rem; padding: 0.08rem 0.5rem 0.08rem 0; color: var(--ink-soft); vertical-align: top; }
  td:first-child { white-space: nowrap; }
  kbd { font-family: var(--mono); font-size: 0.64rem; border: 1px solid var(--rule-strong); padding: 0 0.22rem; color: var(--ink); }
  .note { font-size: 0.68rem; color: var(--ink-faint); margin: 0.3rem 0 0; }
</style>
