// Optional interactive smoke test. Run with Node and jsdom available.
const fs = require('node:fs');
const assert = require('node:assert/strict');
const path = require('node:path');
const { JSDOM } = require('jsdom');
const docs = path.join(__dirname, '..', 'docs');
const input = f => fs.readFileSync(path.join(docs, f), 'utf8');

function page(name) {
  const dom = new JSDOM(input(name + '.html'), {runScripts:'outside-only', url:'https://example.org/Molaris/'+name+'.html'});
  const w = dom.window;
  w.HTMLDialogElement.prototype.showModal = function () { this.open = true; };
  w.HTMLDialogElement.prototype.close = function () { this.open = false; };
  w.HTMLElement.prototype.scrollIntoView = function () {};
  for (const file of ['theme.js','search-index.js','manual.js']) w.eval(input('assets/'+file));
  return w;
}
const home = page('index');
const $ = s => home.document.querySelector(s);
$('#find').click();
assert($('#search').open);
const q = $('#query');
q.value = 'FDI mask';
q.dispatchEvent(new home.Event('input'));
assert([...home.document.querySelectorAll('#matches a')].some(a => a.href.includes('numbering.html')));
q.value='4x';
q.dispatchEvent(new home.Event('input'));
assert($('#matches a').href.endsWith('detail.html'));
assert($('#matches a p').textContent.startsWith('The built-in'));
q.value='mesh';
q.dispatchEvent(new home.Event('input'));
q.dispatchEvent(new home.KeyboardEvent('keydown',{key:'ArrowDown'}));
assert.equal($('#matches a:nth-child(2)').className, 'selected');
$('#search').close();
$('#theme').click();
assert.equal(home.localStorage.getItem('molaris-appearance'),'light');
$('#theme').click();
assert.equal(home.document.documentElement.dataset.mode,'dark');
$('#menu').click();
assert.equal($('#menu').getAttribute('aria-expanded'),'true');
$('#closemenu').click();
assert.equal($('#menu').getAttribute('aria-expanded'),'false');
$('.shot').click();
assert($('#photo').open);
assert($('#photo img').src.endsWith('/assets/demo-map.webp'));
$('#photo img').click();
assert(!$('#photo').open);
const w = page('numbering');
const chart = w.document.querySelector('.chart');
assert.equal(chart.querySelectorAll('button').length,52);
assert.equal(chart.querySelectorAll('.half').length,8);
assert.equal(chart.querySelector('[aria-label="FDI 65"]').parentElement.dataset.caption,'Upper left · Primary');
assert.equal(chart.querySelector('[aria-label="FDI 46"]').parentElement.dataset.caption,'Lower right · Permanent');
for (const b of chart.querySelectorAll('button')) {
  b.click();
  assert(chart.querySelector('output').textContent.startsWith('FDI '+b.textContent+' · '));
  assert.equal(chart.querySelectorAll('[aria-pressed=true]').length,1);
}
for (const [n,s] of [[55,'15'],[35,'75'],[26,'no primary'],[41,'81'],[72,'32']]) {
  chart.querySelector('[aria-label="FDI '+n+'"]').click();
  assert(chart.querySelector('output').textContent.includes(s));
}
const detail = page('detail');
const slider=detail.document.querySelector('.swipe input');
slider.value='29';slider.dispatchEvent(new detail.Event('input'));
assert.equal(slider.parentElement.style.getPropertyValue('--pos'),'29%');
for (const window of [home,w,detail]) window.close();
console.log('Search, theme, drawer, images, 52 FDI slots and comparison slider passed');
