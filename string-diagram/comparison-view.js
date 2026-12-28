/* The equivalence certificate: what two signatures agree and disagree about.
 *
 * The verdict comes first and in words, because the verdict is the deliverable
 * and "equal signatures" means something specific that a percentage would
 * misrepresent. Below it, the generators that only one model has — which is
 * where a disagreement actually lives — and the typed-wire chart of Figure 20.
 */
(function () {
  'use strict';

  var rep = (promenade.artifact() || {}).value || {};
  var root = document.getElementById('root');

  var style = document.createElement('style');
  style.textContent = [
    '*{box-sizing:border-box}',
    '.wrap{padding:20px 22px 40px;max-width:1220px;margin:0 auto;',
    ' font:13px/1.5 -apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif}',
    'h1{margin:0 0 4px;font-size:19px;font-weight:650}',
    'h2{margin:26px 0 8px;font-size:14px;font-weight:650}',
    '.verdict{border:1px solid var(--border);border-left-width:4px;border-radius:0 8px 8px 0;',
    ' background:var(--bg-soft);padding:13px 16px;margin:14px 0 6px}',
    '.verdict .headline{font-size:15px;font-weight:650;margin-bottom:5px}',
    '.verdict p{margin:0;color:var(--text-dim);max-width:88ch}',
    '.v-equal{border-left-color:var(--ok)}.v-equal .headline{color:var(--ok)}',
    '.v-incl{border-left-color:var(--accent)}.v-incl .headline{color:var(--accent)}',
    '.v-diff{border-left-color:var(--warn)}.v-diff .headline{color:var(--warn)}',
    '.sides{color:var(--text-dim);margin:0 0 4px}',
    '.cards{display:grid;grid-template-columns:repeat(auto-fit,minmax(132px,1fr));gap:10px;margin-top:14px}',
    '.card{background:var(--bg-soft);border:1px solid var(--border);border-radius:8px;padding:10px 12px}',
    '.card .k{color:var(--text-dim);font-size:11px;text-transform:uppercase;letter-spacing:.04em}',
    '.card .v{font-size:22px;font-weight:650;margin-top:2px;font-variant-numeric:tabular-nums}',
    '.note{border-left:3px solid var(--warn);background:var(--bg-soft);padding:9px 12px;',
    ' border-radius:0 5px 5px 0;margin:8px 0;color:var(--text-dim);max-width:88ch}',
    'table{border-collapse:collapse;width:100%;font-size:12.5px}',
    'th,td{border:1px solid var(--border);padding:5px 8px;text-align:left;vertical-align:top}',
    'th{background:var(--bg-soft);color:var(--text-dim);font-weight:600;position:sticky;top:0}',
    '.scroll{max-height:56vh;overflow:auto;border:1px solid var(--border);border-radius:8px}',
    '.scroll.fit{display:inline-block;max-width:100%}',
    '.scroll table{border:0}.scroll th,.scroll td{border-left:0;border-top:0}',
    '.scroll th:last-child,.scroll td:last-child{border-right:0}',
    'code{font:11.5px ui-monospace,Menlo,monospace;background:var(--bg-soft);',
    ' border-radius:3px;padding:1px 4px}',
    '.mark{font-weight:650}',
    '.m-match{color:var(--ok)}.m-left{color:var(--accent)}.m-right{color:var(--warn)}',
    '.filters{display:flex;gap:6px;margin:0 0 8px;flex-wrap:wrap}',
    'button{font:inherit;font-size:12px;padding:3px 11px;border-radius:999px;cursor:pointer;',
    ' border:1px solid var(--border);background:var(--bg);color:var(--text-dim)}',
    'button[aria-pressed="true"]{background:var(--accent-soft);border-color:var(--accent);',
    ' color:var(--text)}',
    '.mx{border-collapse:separate;border-spacing:0;font-size:11px;width:auto}',
    '.mx th{padding:3px 5px;font-weight:600;background:transparent;position:static}',
    '.mx th.col{writing-mode:vertical-rl;transform:rotate(180deg);text-align:left;',
    ' vertical-align:bottom;white-space:nowrap;border:0}',
    '.mx th.row{text-align:right;white-space:nowrap;border:0;color:var(--text-dim)}',
    '.mx td{border:1px solid var(--border);width:22px;height:20px;padding:0;text-align:center}',
    '.mx .bars{display:flex;gap:1px;justify-content:center;align-items:center;height:100%}',
    '.mx .bar{width:4px;height:13px;border-radius:1px}',
    '.legend{display:flex;flex-wrap:wrap;gap:12px;margin-top:8px;color:var(--text-dim);font-size:11.5px}',
    '.legend span{display:inline-flex;align-items:center;gap:5px}',
    '.dot{width:8px;height:8px;border-radius:2px;flex:none}',
    '.empty{color:var(--text-dim);font-style:italic}',
    'ul{margin:6px 0 0;padding-left:18px;color:var(--text-dim)}',
  ].join('');
  document.head.appendChild(style);

  function e(tag, cls, text) {
    var n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text != null) n.textContent = text;
    return n;
  }

  function typeColor(t) {
    if (t == null || t === 'None' || t === 'null') return 'var(--text-dim)';
    try { return promenade.color('objectType', t); } catch (_) { return 'var(--accent)'; }
  }

  var names = rep.names || {};
  var left = names.left || 'baseline';
  var right = names.right || 'candidate';

  var wrap = e('main', 'wrap');
  root.style.cssText = 'overflow:auto;height:100%';
  root.appendChild(wrap);

  wrap.appendChild(e('h1', '', 'Equivalence certificate'));
  var notations = rep.notations || {};
  function sideLabel(name, notation) {
    // The name falls back to the notation when a signature has nothing better
    // to be called, and "Petri net (Petri net)" helps nobody.
    return notation && notation !== name ? name + ' (' + notation + ')' : name;
  }
  wrap.appendChild(e('p', 'sides',
    sideLabel(left, notations.left) + '  •  ' + sideLabel(right, notations.right)
    + '  •  compared as ' + (rep.basis || 'generator cospans')));

  // The headline is the most-read line in the report, so it says what was
  // actually compared. A projection agreeing is not two models having the
  // same signature, and a headline that said so would be the one sentence
  // most likely to be quoted out of context.
  var HEADLINE = rep.certificate ? {
    equal: 'The two models have the same signature.',
    'left-included': left + '’s signature is contained in ' + right + '’s.',
    'right-included': right + '’s signature is contained in ' + left + '’s.',
    incomparable: 'Neither signature contains the other.',
  } : {
    equal: 'The two models have the same typed arities.',
    'left-included': left + '’s typed arities all occur in ' + right + '’s.',
    'right-included': right + '’s typed arities all occur in ' + left + '’s.',
    incomparable: 'Each model has typed arities the other does not.',
  };
  var TONE = {
    equal: 'v-equal', 'left-included': 'v-incl', 'right-included': 'v-incl',
    incomparable: 'v-diff',
  };
  var box = e('div', 'verdict ' + (TONE[rep.verdict] || 'v-diff'));
  box.appendChild(e('div', 'headline', HEADLINE[rep.verdict] || 'No verdict.'));
  box.appendChild(e('p', '', rep.reading || ''));
  wrap.appendChild(box);

  var st = rep.stats || {};
  var cards = e('div', 'cards');
  [['Shared', st.shared],
   ['Only ' + left, st.onlyLeft],
   ['Only ' + right, st.onlyRight],
   ['Boundary set aside', st.boundaryExcluded]]
    .forEach(function (pair) {
      var c = e('div', 'card');
      c.appendChild(e('div', 'k', pair[0]));
      c.appendChild(e('div', 'v', String(pair[1] == null ? 0 : pair[1])));
      cards.appendChild(c);
    });
  wrap.appendChild(cards);

  (rep.notes || []).forEach(function (n) { wrap.appendChild(e('div', 'note', n)); });

  // ---- generators --------------------------------------------------------
  var rows = rep.rows || [];
  wrap.appendChild(e('h2', '', 'Generators'));
  if (!rows.length) {
    wrap.appendChild(e('p', 'empty', 'Neither signature has a non-boundary generator.'));
  } else {
    // Always the differing rows first, even on an equal verdict: the table is
    // where a disagreement is read, and a real object-centric net has
    // thousands of generators. Rendering all of them was a frozen panel, and
    // a signature is not something anyone reads row by row anyway.
    var mode = 'differing';
    var PAGE = 300;
    var limit = PAGE;
    var filters = e('div', 'filters');
    var table = e('table');
    var body = document.createElement('tbody');
    var more = e('div', 'filters');

    function label(row) {
      if (row.status === 'match') return { text: 'both', cls: 'm-match' };
      if (row.status === 'left-only') return { text: 'only ' + left, cls: 'm-left' };
      return { text: 'only ' + right, cls: 'm-right' };
    }

    function render() {
      body.textContent = '';
      more.textContent = '';
      var shown = 0;
      var matching = 0;
      rows.forEach(function (row) {
        if (mode === 'differing' && row.status === 'match') return;
        matching++;
        if (shown >= limit) return;
        shown++;
        var tr = e('tr');
        var td0 = e('td');
        td0.appendChild(e('code', '', row.label));
        tr.appendChild(td0);
        tr.appendChild(e('td', '', row.arity));
        var m = label(row);
        tr.appendChild(e('td', 'mark ' + m.cls, m.text));
        [row.left, row.right].forEach(function (side) {
          var td = e('td');
          if (!side) {
            td.appendChild(e('span', 'empty', '—'));
          } else {
            var ul = document.createElement('ul');
            side.wires.forEach(function (w) { ul.appendChild(e('li', '', w)); });
            if (side.moreWires) {
              ul.appendChild(e('li', 'empty', '… and ' + side.moreWires + ' more'));
            }
            if (!side.wires.length) td.appendChild(e('span', 'empty', 'no legs'));
            else td.appendChild(ul);
            if (side.count > 1) td.appendChild(e('div', 'empty', side.count + ' contexts'));
          }
          tr.appendChild(td);
        });
        body.appendChild(tr);
      });
      if (!shown) {
        var tr = e('tr');
        var td = e('td');
        td.colSpan = 5;
        td.appendChild(e('span', 'empty', mode === 'differing'
          ? 'Every generator is shared — switch to "all" to list them.'
          : 'Nothing to list.'));
        tr.appendChild(td);
        body.appendChild(tr);
      }
      var omitted = (rep.rowsOmitted || {});
      var hidden = mode === 'differing'
        ? (omitted.differing || 0)
        : (omitted.differing || 0) + (omitted.matching || 0);
      if (hidden) {
        more.appendChild(e('span', 'empty',
          hidden + ' further row' + (hidden === 1 ? ' is' : 's are')
          + ' not carried by the report — the counts above are over every '
          + 'generator, the table is a listing.  '));
      }
      if (matching > shown) {
        more.appendChild(e('span', 'empty',
          'Showing ' + shown + ' of ' + matching + '.  '));
        var b = document.createElement('button');
        b.textContent = 'Show ' + Math.min(PAGE, matching - shown) + ' more';
        b.onclick = function () { limit += PAGE; render(); };
        more.appendChild(b);
        var all = document.createElement('button');
        all.textContent = 'Show all ' + matching;
        all.onclick = function () { limit = matching; render(); };
        more.appendChild(all);
      }
    }

    [['differing', 'Differing only'], ['all', 'All ' + rows.length]].forEach(function (opt) {
      var b = document.createElement('button');
      b.textContent = opt[1];
      b.setAttribute('aria-pressed', String(mode === opt[0]));
      b.onclick = function () {
        mode = opt[0];
        limit = PAGE;
        Array.prototype.forEach.call(filters.children, function (c) {
          c.setAttribute('aria-pressed', 'false');
        });
        b.setAttribute('aria-pressed', 'true');
        render();
      };
      filters.appendChild(b);
    });
    wrap.appendChild(filters);

    var head = document.createElement('thead');
    var hr = e('tr');
    ['Activity', 'Typed arity', 'Present in', 'Legs in ' + left, 'Legs in ' + right]
      .forEach(function (t) { hr.appendChild(e('th', '', t)); });
    head.appendChild(hr);
    table.appendChild(head);
    table.appendChild(body);
    render();
    var scroll = e('div', 'scroll');
    scroll.appendChild(table);
    wrap.appendChild(scroll);
    wrap.appendChild(more);
  }

  // ---- wire chart --------------------------------------------------------
  var mx = rep.wireMatrix || {};
  var acts = mx.activities || [];
  var cells = mx.cells || [];
  var actsDropped = 0;
  var MAX_ACTS = 60;
  if (acts.length > MAX_ACTS) {
    // Same reason as the signature view: a cell per ordered pair does not
    // scale, and the busiest activities are where a difference shows.
    var traffic = {};
    cells.forEach(function (c2) {
      traffic[c2.from] = (traffic[c2.from] || 0) + c2.wires.length;
      traffic[c2.to] = (traffic[c2.to] || 0) + c2.wires.length;
    });
    var kept = acts.slice().sort(function (a, b) {
      return (traffic[b] || 0) - (traffic[a] || 0) || (a < b ? -1 : 1);
    }).slice(0, MAX_ACTS);
    actsDropped = acts.length - kept.length;
    var keep = {};
    kept.forEach(function (a) { keep[a] = 1; });
    acts = acts.filter(function (a) { return keep[a]; });
    cells = cells.filter(function (c2) { return keep[c2.from] && keep[c2.to]; });
  }
  wrap.appendChild(e('h2', '', 'Typed wires'));
  if (!acts.length) {
    wrap.appendChild(e('p', 'empty', 'Neither signature records a wire.'));
  } else {
    if (actsDropped) {
      wrap.appendChild(e('div', 'note',
        'The chart shows the 60 busiest activities; ' + actsDropped + ' more take part '
        + 'and are not drawn. The counts below it are over every wire.'));
    }
    var byCell = {};
    cells.forEach(function (c2) { byCell[c2.from + '␟' + c2.to] = c2.wires; });
    var scroll2 = e('div', 'scroll fit');
    var t2 = e('table', 'mx');
    var th2 = document.createElement('thead');
    var hr2 = e('tr');
    hr2.appendChild(e('th', 'row', 'from \\ to'));
    acts.forEach(function (a) { hr2.appendChild(e('th', 'col', a)); });
    th2.appendChild(hr2);
    t2.appendChild(th2);
    var b2 = document.createElement('tbody');
    acts.forEach(function (from) {
      var tr = e('tr');
      tr.appendChild(e('th', 'row', from));
      acts.forEach(function (to) {
        var td = e('td');
        var cell = byCell[from + '␟' + to];
        if (cell) {
          var bars = e('div', 'bars');
          cell.forEach(function (w) {
            var bar = e('div', 'bar');
            var col = typeColor(w.type);
            if (w.where === 'both') {
              bar.style.background = col;
            } else {
              // A wire only one signature has is drawn hollow, the way Figure
              // 20 marks the cells one model adds.
              bar.style.background = 'transparent';
              bar.style.border = '1.5px solid ' + col;
              bar.style.borderStyle = w.where === 'left' ? 'solid' : 'dashed';
            }
            bar.title = from + ' → ' + to + '  (' + (w.type == null ? '∗' : w.type)
              + ', ' + (w.where === 'both' ? 'both models'
                : w.where === 'left' ? 'only ' + left : 'only ' + right)
              + (w.variable ? ', variable' : '') + ')';
            bars.appendChild(bar);
          });
          td.appendChild(bars);
        }
        tr.appendChild(td);
      });
      b2.appendChild(tr);
    });
    t2.appendChild(b2);
    scroll2.appendChild(t2);
    wrap.appendChild(scroll2);

    var legend = e('div', 'legend');
    (mx.objectTypes || []).forEach(function (t) {
      var s = e('span');
      var d = e('span', 'dot');
      d.style.background = typeColor(t === 'None' ? null : t);
      s.appendChild(d);
      s.appendChild(document.createTextNode(t === 'None' ? 'untyped' : t));
      legend.appendChild(s);
    });
    [['solid', 'in both models'], ['only-left', 'only ' + left], ['only-right', 'only ' + right]]
      .forEach(function (pair) {
        var s = e('span');
        var d = e('span', 'dot');
        if (pair[0] === 'solid') d.style.background = 'var(--text-dim)';
        else {
          d.style.background = 'transparent';
          d.style.border = '1.5px ' + (pair[0] === 'only-left' ? 'solid' : 'dashed')
            + ' var(--text-dim)';
        }
        s.appendChild(d);
        s.appendChild(document.createTextNode(pair[1]));
        legend.appendChild(s);
      });
    wrap.appendChild(legend);

    var counts = mx.counts || {};
    wrap.appendChild(e('p', 'sides',
      (counts.both || 0) + ' wires in both, ' + (counts.onlyLeft || 0) + ' only in ' + left
      + ', ' + (counts.onlyRight || 0) + ' only in ' + right + '.'));
  }

  // ---- boundary ----------------------------------------------------------
  var boundary = rep.boundaryRows || [];
  if (boundary.length) {
    wrap.appendChild(e('h2', '', 'Boundary generators, set aside'));
    wrap.appendChild(e('p', 'sides',
      'These say where a notation opens and closes the system, not what the process '
      + 'does, so they take no part in the verdict (Theorem 6(ii)).'));
    var bt = e('table');
    var bh = document.createElement('thead');
    var bhr = e('tr');
    ['Model', 'Flow object', 'Typed arity'].forEach(function (t) {
      bhr.appendChild(e('th', '', t));
    });
    bh.appendChild(bhr);
    bt.appendChild(bh);
    var bb = document.createElement('tbody');
    boundary.forEach(function (r) {
      var tr = e('tr');
      tr.appendChild(e('td', '', r.side === 'left' ? left : right));
      var td = e('td');
      td.appendChild(e('code', '', r.label));
      tr.appendChild(td);
      tr.appendChild(e('td', '', r.arity));
      bb.appendChild(tr);
    });
    bt.appendChild(bb);
    wrap.appendChild(bt);
  }
})();
