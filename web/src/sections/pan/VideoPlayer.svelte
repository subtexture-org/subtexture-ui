<script lang="ts">
  // One clip, as big as the stage allows, with the browser's own controls
  // for the mouse. The keyboard stays with the section: the player is never
  // allowed to keep the focus, so the arrows always move between clips and
  // Space plays and pauses (goodlux, 2026-11-15). Deliberately plain: no
  // playlist, no ordering. That is the video app's.
  import type { Video } from './api'
  import { thumbUrl, mediaUrl } from './api'
  import TextOverlay from './TextOverlay.svelte'

  interface Props {
    video: Video
    onclose: () => void
    paused?: boolean
    /** The render prompt and the description over the clip, at this strength; null is off. */
    textOpacity?: number | null
    textColour?: boolean
  }
  let { video, onclose, paused = $bindable(false), textOpacity = null, textColour = true }: Props = $props()
</script>

<div class="player">
  {#key video.id}
    <!-- svelte-ignore a11y_media_has_caption -->
    <video
      src={mediaUrl(video.id)}
      poster={thumbUrl(video.id)}
      controls
      autoplay
      playsinline
      tabindex="-1"
      bind:paused
      onfocus={(e) => e.currentTarget.blur()}
    ></video>
  {/key}
  <!-- Clear of the player's own controls along the foot, so they still take the mouse. -->
  {#if textOpacity != null}<TextOverlay id={video.id} opacity={textOpacity} colour={textColour} foot={64} />{/if}
  <button class="close" tabindex="-1" onmousedown={(e) => e.preventDefault()} onclick={onclose} title="back to the grid (Esc)">✕</button>
</div>

<style>
  .player { position: absolute; inset: 0; background: var(--stage); display: flex; align-items: center; justify-content: center; }
  video { max-width: 100%; max-height: 100%; display: block; }
  .close {
    position: absolute;
    top: 0.5rem;
    right: 0.5rem;
    border: 0;
    background: rgba(0, 0, 0, 0.5);
    color: #fff;
    font-size: 0.8rem;
    padding: 0.2rem 0.45rem;
    z-index: 4;
  }
</style>
