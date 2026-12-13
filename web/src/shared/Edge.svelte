<script lang="ts">
  // An edge strip, Lightroom's: a thin bar along the screen's edge with a
  // triangle that puts that side's panel away or brings it back. The page
  // places it with the `edge-left` or `edge-right` class.
  import { sides, setSides } from './sides.svelte'

  let { side }: { side: 'left' | 'right' } = $props()

  const open = $derived(sides[side])
  const arrow = $derived(side === 'left' ? (open ? '◂' : '▸') : open ? '▸' : '◂')
</script>

<button
  class="edge edge-{side}"
  onclick={() => setSides({ [side]: !open })}
  title="{open ? 'hide' : 'show'} the {side} panel (Tab: both sides)"
>
  {arrow}
</button>
