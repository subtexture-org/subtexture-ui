<script lang="ts">
  // The skeletons the pose stage read, drawn over the loupe (goodlux,
  // 2026-11-17). Like SAM 3's outlines, the drawing has the image's own
  // pixel size as its coordinate space and fits the frame the way the image
  // does, so every joint lands on the body it was read from, and inside
  // SAM 3's outline of that person when both are on.
  //
  // The points are RTMW's 133, in COCO-WholeBody order: 17 for the body, 6
  // for the feet, 68 for the face, 21 for each hand.
  import type { Poses } from './api'
  import { getPoses } from './api'

  interface Props {
    store: string
    id: string | null
  }
  let { store, id }: Props = $props()

  const cache = new Map<string, Poses>()
  let poses = $state<Poses | null>(null)
  let note = $state<string | null>(null)
  $effect(() => {
    const want = id
    const st = store
    poses = null
    note = null
    if (!want) return
    const hit = cache.get(want)
    if (hit) return void (poses = hit)
    // Asked for once the cursor rests.
    const t = setTimeout(() => {
      getPoses(st, want).then(
        (p) => {
          if (cache.size > 200) cache.delete(cache.keys().next().value!)
          cache.set(want, p)
          if (id === want) poses = p
        },
        (e) => id === want && (note = `could not read the pose: ${(e as Error).message}`),
      )
    }, 120)
    return () => clearTimeout(t)
  })

  // A joint the model was not sure of is not drawn, nor a bone to it.
  const SURE = 1.0
  type Bone = [number, number, 'l' | 'r' | 'c']
  const hand = (b: number, side: 'l' | 'r'): Bone[] =>
    [0, 4, 8, 12, 16].flatMap((f) => [[b, b + f + 1, side], [b + f + 1, b + f + 2, side], [b + f + 2, b + f + 3, side], [b + f + 3, b + f + 4, side]] as Bone[])
  const BONES: Bone[] = [
    [5, 7, 'l'], [7, 9, 'l'], [11, 13, 'l'], [13, 15, 'l'], [5, 11, 'l'], [15, 17, 'l'], [15, 18, 'l'], [15, 19, 'l'],
    [6, 8, 'r'], [8, 10, 'r'], [12, 14, 'r'], [14, 16, 'r'], [6, 12, 'r'], [16, 20, 'r'], [16, 21, 'r'], [16, 22, 'r'],
    [5, 6, 'c'], [11, 12, 'c'], [0, 1, 'c'], [0, 2, 'c'], [1, 3, 'c'], [2, 4, 'c'],
    ...hand(91, 'l'), ...hand(112, 'r'),
  ]
  const JOINTS = [...Array(23).keys()]
  const FACE = Array.from({ length: 68 }, (_, i) => 23 + i)

  const w = $derived(poses?.width ?? 0)
  const h = $derived(poses?.height ?? 0)
  // Sizes against the image, as SAM 3's labels are.
  const u = $derived(Math.max(w, h) / 1000)
  const people = $derived(
    (poses?.people ?? []).map((p) => {
      const ok = (i: number) => p.points[i] && p.points[i][2] > SURE
      return {
        id: p.id,
        bones: BONES.filter(([a, b]) => ok(a) && ok(b)).map(([a, b, s]) => ({ a: p.points[a], b: p.points[b], s, fine: a > 22 })),
        joints: JOINTS.filter(ok).map((i) => ({ p: p.points[i], s: i === 0 ? 'c' : i % 2 ? 'l' : 'r' })),
        face: FACE.filter(ok).map((i) => p.points[i]),
      }
    }),
  )
  const empty = $derived(poses && !poses.people.length ? (poses.posed ? 'pose: no person found' : 'pose: not read for this image yet') : null)
</script>

{#if w && h && people.length}
  <svg class="pose" viewBox="0 0 {w} {h}" preserveAspectRatio="xMidYMid meet" role="img" aria-label="pose skeletons">
    {#each people as person (person.id)}
      <g>
        {#each person.bones as b, i (i)}
          <line class={b.s} class:fine={b.fine} x1={b.a[0]} y1={b.a[1]} x2={b.b[0]} y2={b.b[1]} stroke-width={u * (b.fine ? 1.6 : 4)} />
        {/each}
        {#each person.face as f, i (i)}<circle class="face" cx={f[0]} cy={f[1]} r={u * 1.4} />{/each}
        {#each person.joints as j, i (i)}<circle class={j.s} cx={j.p[0]} cy={j.p[1]} r={u * 5} />{/each}
      </g>
    {/each}
  </svg>
{:else if note || empty}
  <p class="none">{note ?? empty}</p>
{/if}

<style>
  .pose {
    position: absolute;
    inset: 12px;
    width: calc(100% - 24px);
    height: calc(100% - 24px);
    pointer-events: none;
    z-index: 2;
    filter: drop-shadow(0 0 2px rgba(0, 0, 0, 0.9));
  }
  line { stroke-linecap: round; opacity: 0.9; }
  /* The person's own left warm, right cool, the middle pale: which arm is
     which stays readable when they cross. */
  .l { stroke: #ff9a3c; fill: #ffc98f; }
  .r { stroke: #37c8ff; fill: #a6e6ff; }
  .c { stroke: #f1eedf; fill: #fff; }
  circle { stroke: rgba(0, 0, 0, 0.7); stroke-width: 1px; vector-effect: non-scaling-stroke; }
  .face { fill: #f1eedf; stroke: none; opacity: 0.85; }
  .none {
    position: absolute;
    left: 50%;
    top: 18px;
    transform: translateX(-50%);
    margin: 0;
    padding: 2px 10px;
    font-size: 0.72rem;
    color: var(--stage-soft);
    background: rgba(0, 0, 0, 0.6);
    pointer-events: none;
    z-index: 2;
  }
</style>
