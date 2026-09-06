<script lang="ts">
  /**
   * The note itself, on hover. A card can only ever advertise that notes exist; being
   * able to read them without opening the card is what stops notes from becoming the
   * thing you write once and never see again.
   */
  let { anchor, text, title }: { anchor: DOMRect; text: string; title: string } = $props();

  // Prefer the right of the card, flip left when there is no room.
  const W = 300;
  const left = $derived(anchor.right + 10 + W < innerWidth ? anchor.right + 10 : anchor.left - W - 10);
  const top = $derived(Math.min(Math.max(8, anchor.top), innerHeight - 190));
</script>

<div class="peek brut" style={`left:${left}px; top:${top}px; width:${W}px`} role="tooltip">
  <span class="head">{title}</span>
  <p>{text}</p>
</div>

<style>
  .peek {
    position: fixed; z-index: 68;
    padding: 9px 11px; border-radius: 8px;
    pointer-events: none;                 /* never steals the hover that opened it */
    animation: fade 120ms var(--ease);
  }
  @keyframes fade { from { opacity: 0; transform: translateX(-4px) } }

  .head {
    display: block; font-family: var(--display); font-weight: 700; font-size: 10.5px;
    letter-spacing: .04em; text-transform: uppercase; color: var(--ink-faint);
    margin-bottom: 5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  }
  p {
    margin: 0; font-size: 12.5px; line-height: 1.45; color: var(--ink);
    display: -webkit-box; -webkit-line-clamp: 8; line-clamp: 8;
    -webkit-box-orient: vertical; overflow: hidden;
  }
</style>
