const box = document.createElement('input');
box.id = 'soft-keyboard';
box.type = 'text';
box.tabIndex = -1;
box.spellcheck = false;
for (const [name, value] of [['autocapitalize', 'none'], ['autocorrect', 'off'], ['enterkeyhint', 'done'], ['aria-label', 'Text']]) box.setAttribute(name, value);
box.style.cssText = 'position:fixed;left:0;top:0;width:100%;height:24px;margin:0;padding:0;border:0;opacity:0;pointer-events:none;font-size:16px';
document.body.appendChild(box);
let wanted = false;
const hold = () => { if (wanted && document.activeElement !== box) box.focus({ preventScroll: true }); };
box.addEventListener('input', () => heard('', box.value));
box.addEventListener('keydown', (e) => {
  if (e.key !== 'Enter' && e.key !== 'Escape') return;
  e.preventDefault();
  if (!e.repeat) heard(e.key, box.value);
});
addEventListener('touchend', hold);
addEventListener('click', hold);
return (kind, text) => {
  if (box.value !== text) box.value = text;
  if (kind === undefined) return;
  wanted = kind !== null;
  if (wanted) {
    box.inputMode = kind === 'email' ? 'email' : 'text';
    box.autocomplete = kind === 'email' ? 'email' : 'one-time-code';
    hold();
  } else {
    box.blur();
    document.getElementById('view')?.focus({ preventScroll: true });
  }
};
