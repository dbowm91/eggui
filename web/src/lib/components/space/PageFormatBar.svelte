<script lang="ts">
  import type { InlineFormat } from '../../inline-format';

  /**
   * Space M014: the formatting controls of the document.
   *
   * The owner selects words and presses a control, so bold, italic, code and a
   * link never need Markdown. The controls keep the selection, because a press
   * that moved the focus would lose the words it formats.
   */
  let {
    disabled = false,
    onFormat,
    onLink
  }: {
    disabled?: boolean;
    onFormat: (format: InlineFormat) => void;
    onLink: () => void;
  } = $props();

  /** Keep the selection in the document while a control is pressed. */
  function keepSelection(event: MouseEvent): void {
    event.preventDefault();
  }
</script>

<div class="page-format-bar" role="group" aria-label="Formatting">
  <button
    type="button"
    class="page-format-button page-format-bold"
    aria-label="Bold"
    title="Bold"
    {disabled}
    onmousedown={keepSelection}
    onclick={() => onFormat('bold')}
  >B</button>
  <button
    type="button"
    class="page-format-button page-format-italic"
    aria-label="Italic"
    title="Italic"
    {disabled}
    onmousedown={keepSelection}
    onclick={() => onFormat('italic')}
  >I</button>
  <button
    type="button"
    class="page-format-button page-format-code"
    aria-label="Code"
    title="Code"
    {disabled}
    onmousedown={keepSelection}
    onclick={() => onFormat('code')}
  >&lt;/&gt;</button>
  <button
    type="button"
    class="page-format-button page-format-link"
    aria-label="Link"
    title="Link"
    {disabled}
    onmousedown={keepSelection}
    onclick={onLink}
  >Link</button>
</div>

<style>
  .page-format-bar { display: flex; flex: 0 0 auto; align-items: center; gap: .1rem; }
  .page-format-button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 28px;
    height: 28px;
    padding: 0 .3rem;
    border: 1px solid transparent;
    border-radius: .35rem;
    background: transparent;
    color: var(--text-muted, #888);
    font: inherit;
    font-size: var(--fs-base);
    line-height: 1;
    cursor: pointer;
  }
  .page-format-button:hover:not(:disabled) { color: inherit; background: var(--surface-raised, rgba(127,127,127,.12)); }
  .page-format-button:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  .page-format-button:disabled { opacity: .45; cursor: default; }
  .page-format-bold { font-weight: 750; }
  .page-format-italic { font-family: Georgia, 'Times New Roman', serif; font-style: italic; }
  .page-format-code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: var(--fs-md); }
  .page-format-link { padding: 0 .45rem; font-size: var(--fs-md); }
  @media (max-width: 639px) {
    /* Space M015: the phone head is one row, so the controls are compact. */
    .page-format-button { min-width: 30px; height: 30px; }
    .page-format-link { padding: 0 .35rem; font-size: var(--fs-md); }
  }
</style>
