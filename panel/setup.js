const STEPS = ['welcome', 'import', 'protection', 'search', 'lock'];
const ENGINES = [
  ['duckduckgo', 'DuckDuckGo', 'Doesn’t follow you. Good results for most things.'],
  ['brave', 'Brave Search', 'Its own index, and it doesn’t follow you.'],
  ['startpage', 'Startpage', 'Google’s results without Google knowing who asked.'],
  ['mojeek', 'Mojeek', 'Small and independent, with its own index.'],
  ['qwant', 'Qwant', 'A European search engine that doesn’t follow you.'],
  ['ecosia', 'Ecosia', 'Plants trees with its profit.'],
  ['google', 'Google', 'The best known results. Google keeps what you search for.'],
  ['bing', 'Bing', 'Microsoft keeps what you search for.'],
];
let step = 'welcome', bring = null;
const picked = name => document.querySelector(`[name=${name}]:checked`)?.value;
const say = text => { $('message').textContent = text; };

for (const [id, name, note] of ENGINES) {
  const o = make('label', '', { className: 'option' }), t = make('span');
  t.append(make('b', name), note);
  o.append(make('input', '', { type: 'radio', name: 'search', value: id, checked: id === 'duckduckgo' }), t);
  $('engines').append(o);
}
drawIcons();
drawBars($('bars'));
$('logo').replaceWith(icon('tower', 'tower'));

function go(to) {
  step = to;
  STEPS.forEach(id => { $(id).classList.toggle('on', id === step); $(id).inert = id !== step; });
  $('bars').classList.toggle('dim', step !== 'welcome');
  $('nav').classList.toggle('on', step !== 'welcome');
  // Looking for browsers only starts when you get here.
  if (step === 'import') bring ??= importer($('importing'), () => queueMicrotask(update));
  if (step === 'protection') (document.querySelector('[name=choice]:checked') || document.querySelector('[name=choice]')).focus({ focusVisible: false });
  if (step === 'lock') $('first').focus();
  scrollTo(0, 0);
  update();
  say('');
}

function update() {
  const ready = { import: () => bring?.ready(), protection: () => !!picked('choice'), lock: () => !!$('first').value };
  $('next').disabled = !(ready[step]?.() ?? true);
  $('next').lastChild.textContent = step === 'lock' ? 'Lock and finish' : step === 'import' && bring ? bring.label() : 'Next';
  $('skip').hidden = !['import', 'lock'].includes(step);
  $('skip').textContent = step === 'import' ? 'Not now' : 'Finish without a password';
  $('historyNote').hidden = !(picked('choice') === 'privacy' && bring?.picked().has('history'));
}

/** Rook restarts with the choices in place. */
async function finish(password) {
  const all = [...document.querySelectorAll('button')].filter(b => !b.disabled);
  all.forEach(b => { b.disabled = true; });
  try {
    if (password) await rook('/lock', { old: '', new: password });
    await rook('/choose/' + picked('choice'), true);
    await rook('/settings', { search: picked('search') });
    await restartRook();
  } catch (e) {
    all.forEach(b => { b.disabled = false; });
    update();
    say(why(e));
  }
}

async function next() {
  if ($('next').disabled) return;
  if (step === 'import' && !(await bring.next())) return;
  if (step !== 'lock') return go(STEPS[STEPS.indexOf(step) + 1]);
  const problem = passwordProblem($('first').value, $('again').value);
  if (problem) return say(problem);
  finish($('first').value);
}

$('start').onclick = () => go('import');
$('back').onclick = () => { if (step !== 'import' || !bring.back()) go(STEPS[STEPS.indexOf(step) - 1]); };
$('next').onclick = next;
$('skip').onclick = async () => {
  if (step === 'lock') return finish('');
  await bring.leave();
  go('protection');
};
$('lockForm').onsubmit = e => { e.preventDefault(); next(); };
document.addEventListener('input', update);
document.addEventListener('keydown', e => { if (e.key === 'Enter' && e.target.type === 'radio') next(); });
