<script lang="ts">
  // One clip, as big as the stage allows, with the browser's own controls.
  // Deliberately plain: no playlist, no ordering. That is the video app's.
  import type { Video } from './api'
  import { thumbUrl, mediaUrl } from './api'

  interface Props {
    video: Video
    onclose: () => void
  }
  let { video, onclose }: Props = $props()
</script>

<div class="player">
  {#key video.id}
    <!-- svelte-ignore a11y_media_has_caption -->
    <video src={mediaUrl(video.id)} poster={thumbUrl(video.id)} controls autoplay playsinline></video>
  {/key}
  <button class="close" onclick={onclose} title="back to the grid (Esc)">✕</button>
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
  }
</style>
