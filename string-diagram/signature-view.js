/* The cospan signature of a model: its typed wires and its generators.
 *
 * Dependency-free on purpose. The whole point of a signature is that it is a
 * finite list of small facts, and a finite list of small facts renders in
 * plain DOM. Every colour comes from the host's theme tokens or its object-type
 * registry, so a signature of the same log looks the same beside the metro map
 * and the OCPN viewer.
 */
(function () {
  'use strict';

  var sig = (promenade.artifact() || {}).value || {};
  var root = document.getElementById('root');

  var style = document.createElement('style');
  style.textContent = [
    '*{box-sizing:border-box}',
    '.wrap{padding:20px 22px 40px;max-width:1220px;margin:0 auto;',
    ' font:13px/1.5 -apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif}',
    'h1{margin:0 0 4px;font-size:19px;font-weight:650}',
    'h2{margin:26px 0 8px;font-size:14px;font-weight:650}',
    '.sub{color:var(--text-dim);margin:0 0 16px;max-width:76ch}',
    '.cards{display:grid;grid-template-columns:repeat(auto-fit,minmax(132px,1fr));gap:10px}',
    '.card{background:var(--bg-soft);border:1px solid var(--border);border-radius:8px;padding:10px 12px}',
    '.card .k{color:var(--text-dim);font-size:11px;text-transform:uppercase;letter-spacing:.04em}',
    '.card .v{font-size:22px;font-weight:650;margin-top:2px;font-variant-numeric:tabular-nums}',
    '.badge{display:inline-block;border-radius:999px;padding:2px 9px;font-size:11px;font-weight:600;',
    ' border:1px solid var(--border);background:var(--bg-soft);color:var(--text-dim);margin-left:8px;vertical-align:2px}',
    '.badge.ok{border-color:var(--ok);color:var(--ok)}',
    '.badge.warn{border-color:var(--warn);color:var(--warn)}',
    '.note{border-left:3px solid var(--warn);background:var(--bg-soft);padding:9px 12px;',
    ' border-radius:0 5px 5px 0;margin:8px 0;color:var(--text-dim);max-width:88ch}',
    'table{border-collapse:collapse;width:100%;font-size:12.5px}',
    'th,td{border:1px solid var(--border);padding:5px 8px;text-align:left;vertical-align:top}',
    'th{background:var(--bg-soft);color:var(--text-dim);font-weight:600;position:sticky;top:0}',
    'td.n{text-align:right;font-variant-numeric:tabular-nums;color:var(--text-dim)}',
    '.scroll{max-height:62vh;overflow:auto;border:1px solid var(--border);border-radius:8px}',
    '.scroll.fit{display:inline-block;max-width:100%}',
    '.scroll table{border:0}.scroll th,.scroll td{border-left:0;border-top:0}',
    '.scroll th:last-child,.scroll td:last-child{border-right:0}',
    'code{font:11.5px ui-monospace,Menlo,monospace;background:var(--bg-soft);',
    ' border-radius:3px;padding:1px 4px}',
    '.legs{display:inline-flex;flex-wrap:wrap;gap:4px;vertical-align:middle}',
    '.arity{display:flex;align-items:center;gap:6px;flex-wrap:wrap}',
    '.leg{display:inline-flex;align-items:center;gap:4px;border:1px solid var(--border);',
    ' border-radius:4px;padding:1px 6px;font:11.5px ui-monospace,Menlo,monospace;white-space:nowrap}',
    '.dot{width:7px;height:7px;border-radius:50%;flex:none}',
    '.var{font-weight:700}',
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
    '.empty{color:var(--text-dim);font-style:italic}',
    '.filters{display:flex;gap:6px;margin:10px 0 0;flex-wrap:wrap;align-items:center}',
    'button{font:inherit;font-size:12px;padding:3px 11px;border-radius:999px;cursor:pointer;',
    ' border:1px solid var(--border);background:var(--bg);color:var(--text-dim)}',
  ].join('');
  document.head.appendChild(style);

  function e(tag, cls, text) {
    var n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text != null) n.textContent = text;
    return n;
  }

  function typeColor(t) {
    if (t == null) return 'var(--text-dim)';
    try { return promenade.color('objectType', t); } catch (_) { return 'var(--accent)'; }
  }

  function typeName(t) { return t == null ? '∗' : t; }

  // The payload interns activity labels and object types into two tables and
  // names them by index everywhere, because written out in full a signature
  // of a real net is megabytes of the same strings. Everything below reads
  // through these.
  var LABELS = sig.labels || [];
  var TYPES = sig.types || [null];
  function labelOf(i) { return LABELS[i] != null ? LABELS[i] : '?'; }
  function typeOf(i) { return TYPES[i === undefined ? 0 : i]; }
  function legs(list) {
    return (list || []).map(function (p) {
      return { other: labelOf(p.a), type: typeOf(p.t), variable: !!p.v };
    });
  }
  function arity(list) {
    return (list || []).map(function (a) {
      return { type: typeOf(a.t), count: a.n, variable: !!a.v };
    });
  }
  function arityOfLegs(list) {
    var seen = {}, out = [];
    legs(list).forEach(function (p) {
      var k = typeName(p.type) + (p.variable ? '*' : '');
      if (!seen[k]) { seen[k] = { type: p.type, variable: p.variable, count: 0 }; out.push(seen[k]); }
      seen[k].count++;
    });
    out.sort(function (a, b) { return typeName(a.type) < typeName(b.type) ? -1 : 1; });
    return out;
  }
  var wires = (sig.wires || []).map(function (w) {
    return { src: labelOf(w.s), tgt: labelOf(w.d), type: typeOf(w.t), variable: !!w.v };
  });

  var wrap = e('main', 'wrap');
  root.style.cssText = 'overflow:auto;height:100%';
  root.appendChild(wrap);

  // ---- heading -----------------------------------------------------------
  var h1 = e('h1', '', 'Signature of the ' + (sig.notationLabel || 'model'));
  h1.appendChild(e('span', 'badge ' + (sig.certificate ? 'ok' : 'warn'),
    sig.certificate ? 'full resolution' : 'typed-arity projection'));
  wrap.appendChild(h1);
  wrap.appendChild(e('p', 'sub', sig.certificate
    ? ('One generator for every context an activity can fire in: which typed objects it '
       + 'takes, which it returns, and to whom. Nothing about the places, gateways or '
       + 'operator nodes that carried them survives here — that is what makes two '
       + 'signatures comparable across notations.')
    : ('How many objects of each type each activity takes and returns, without recording '
       + 'which activities they come from or go to. This is a projection of the signature: '
       + 'small enough to compute on a model whose full context set is not, and not the '
       + 'certificate Theorem 6 is about.')));

  var st = sig.stats || {};
  var cards = e('div', 'cards');
  [['Generators', st.generators], ['Activities', st.activities],
   ['Typed wires', st.wires], ['Object types', st.objectTypes || 0]]
    .forEach(function (pair) {
      var c = e('div', 'card');
      c.appendChild(e('div', 'k', pair[0]));
      c.appendChild(e('div', 'v', String(pair[1] == null ? 0 : pair[1])));
      cards.appendChild(c);
    });
  wrap.appendChild(cards);

  if (sig.termini === 'explicit') {
    wrap.appendChild(e('div', 'note',
      'Objects that end at a sink are surfaced as explicit boundary legs. Compare this '
      + 'only against a signature extracted the same way.'));
  }
  (sig.warnings || []).forEach(function (w) { wrap.appendChild(e('div', 'note', w)); });
  if ((sig.boundaryLabels || []).length) {
    wrap.appendChild(e('div', 'note',
      'The generators for ' + sig.boundaryLabels.length + ' boundary flow object'
      + (sig.boundaryLabels.length === 1 ? ' are' : 's are') + ' recorded here and marked, '
      + 'but they say where the notation opens and closes the system rather than what the '
      + 'process does, so a comparison leaves them out (Theorem 6(ii)).'));
  }

  // ---- typed wires -------------------------------------------------------
  wrap.appendChild(e('h2', '', 'Typed wires'));
  if (!wires.length) {
    wrap.appendChild(e('p', 'empty', 'No activity hands an object to another one.'));
  } else {
    var acts = [];
    var seen = {};
    wires.forEach(function (w) {
      [w.src, w.tgt].forEach(function (a) {
        if (!seen[a]) { seen[a] = 1; acts.push(a); }
      });
    });
    acts.sort();
    // A cell per ordered pair: a few hundred activities is tens of thousands
    // of cells, which is a chart nobody can read and a table that takes a
    // second to lay out. The ones with the most traffic are the ones worth
    // seeing.
    var MAX_ACTS = 60;
    var dropped = 0;
    if (acts.length > MAX_ACTS) {
      var traffic = {};
      wires.forEach(function (w) {
        traffic[w.src] = (traffic[w.src] || 0) + 1;
        traffic[w.tgt] = (traffic[w.tgt] || 0) + 1;
      });
      var kept = acts.slice().sort(function (a, b) {
        return (traffic[b] || 0) - (traffic[a] || 0) || (a < b ? -1 : 1);
      }).slice(0, MAX_ACTS);
      dropped = acts.length - kept.length;
      var keep = {};
      kept.forEach(function (a) { keep[a] = 1; });
      acts = acts.filter(function (a) { return keep[a]; });
      wires = wires.filter(function (w) { return keep[w.src] && keep[w.tgt]; });
    }
    var byCell = {};
    var typesUsed = [];
    var typeSeen = {};
    wires.forEach(function (w) {
      var k = w.src + '␟' + w.tgt;
      (byCell[k] = byCell[k] || []).push(w);
      var tn = typeName(w.type);
      if (!typeSeen[tn]) { typeSeen[tn] = 1; typesUsed.push(w.type); }
    });

    if (dropped) {
      wrap.appendChild(e('div', 'note',
        'The chart shows the 60 busiest activities; ' + dropped + ' more are in the '
        + 'signature and not drawn. The generator table below is complete.'));
    }
    var scroll = e('div', 'scroll fit');
    var table = e('table', 'mx');
    var head = e('tr');
    head.appendChild(e('th', 'row', 'from \\ to'));
    acts.forEach(function (a) { head.appendChild(e('th', 'col', a)); });
    var thead = document.createElement('thead');
    thead.appendChild(head);
    table.appendChild(thead);
    var body = document.createElement('tbody');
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
            bar.style.background = typeColor(w.type);
            if (w.variable) {
              // A variable arc is drawn hollow: the wire is there, the number
              // of objects on it is not fixed.
              bar.style.background = 'transparent';
              bar.style.border = '1.5px solid ' + typeColor(w.type);
            }
            bar.title = from + ' → ' + to + '  (' + typeName(w.type)
              + (w.variable ? ', variable' : '') + ')';
            bars.appendChild(bar);
          });
          td.appendChild(bars);
        }
        tr.appendChild(td);
      });
      body.appendChild(tr);
    });
    table.appendChild(body);
    scroll.appendChild(table);
    wrap.appendChild(scroll);

    var legend = e('div', 'legend');
    typesUsed.sort(function (a, b) { return String(a) < String(b) ? -1 : 1; });
    typesUsed.forEach(function (t) {
      var s = e('span');
      var d = e('span', 'dot');
      d.style.background = typeColor(t);
      s.appendChild(d);
      s.appendChild(document.createTextNode(typeName(t)));
      legend.appendChild(s);
    });
    var hollow = e('span');
    var hd = e('span', 'dot');
    hd.style.border = '1.5px solid var(--text-dim)';
    hollow.appendChild(hd);
    hollow.appendChild(document.createTextNode('variable (n ≥ 0 objects)'));
    legend.appendChild(hollow);
    wrap.appendChild(legend);
  }

  // ---- generators --------------------------------------------------------
  var gens = sig.generators || [];
  wrap.appendChild(e('h2', '', 'Generators'));
  if (!gens.length) {
    wrap.appendChild(e('p', 'empty', 'This model has no activities.'));
    return;
  }

  function arityCell(arity) {
    if (!arity || !arity.length) return e('span', 'empty', '·');
    var box = e('span', 'legs');
    arity.forEach(function (a) {
      var chip = e('span', 'leg');
      var d = e('span', 'dot');
      d.style.background = a.variable ? 'transparent' : typeColor(a.type);
      if (a.variable) d.style.border = '1.5px solid ' + typeColor(a.type);
      chip.appendChild(d);
      chip.appendChild(document.createTextNode(
        typeName(a.type) + (a.count !== 1 ? '×' + a.count : '')));
      box.appendChild(chip);
    });
    return box;
  }

  function legsCell(list, side, label) {
    if (list == null) return e('span', 'empty', 'not recorded');
    var decoded = legs(list);
    if (!decoded.length) return e('span', 'empty', '·');
    var box = e('span', 'legs');
    decoded.forEach(function (p) {
      var chip = e('span', 'leg');
      var d = e('span', 'dot');
      d.style.background = p.variable ? 'transparent' : typeColor(p.type);
      if (p.variable) d.style.border = '1.5px solid ' + typeColor(p.type);
      chip.appendChild(d);
      chip.appendChild(document.createTextNode(
        (side === 'left' ? '← ' : '→ ') + p.other));
      chip.title = (side === 'left' ? p.other + ' —' + typeName(p.type) + '→ ' + label
                                    : label + ' —' + typeName(p.type) + '→ ' + p.other)
        + (p.variable ? '   (n ≥ 0)' : '');
      box.appendChild(chip);
    });
    return box;
  }

  var gscroll = e('div', 'scroll');
  var gtable = e('table');
  var ghead = document.createElement('thead');
  var ghr = e('tr');
  ['Activity', 'Typed arity', 'Consumes from', 'Produces to'].forEach(function (t) {
    ghr.appendChild(e('th', '', t));
  });
  ghead.appendChild(ghr);
  gtable.appendChild(ghead);
  var gbody = document.createElement('tbody');
  // A real object-centric net runs to thousands of generators — an activity
  // shared across k object types has a context per combination of its
  // neighbours. Rendering them all froze the panel, and nobody reads a
  // signature row by row; the counts above are the summary, this is the
  // detail, and it pages.
  var PAGE = 300;
  var limit = PAGE;
  var pager = e('div', 'filters');
  function addRow(g) {
    var label = labelOf(g.label);
    // A full-resolution generator carries its legs; a projection row carries
    // only the arity, and says so rather than showing an empty column.
    var hasLegs = g.left !== undefined && g.left !== null;
    var tr = e('tr');
    var td0 = e('td');
    td0.appendChild(e('code', '', label));
    if (g.boundary) td0.appendChild(e('span', 'badge', 'boundary'));
    tr.appendChild(td0);
    var td1 = e('td');
    var row = e('div', 'arity');
    row.appendChild(arityCell(hasLegs ? arityOfLegs(g.left) : arity(g.leftArity)));
    row.appendChild(e('span', 'empty', '→'));
    row.appendChild(arityCell(hasLegs ? arityOfLegs(g.right) : arity(g.rightArity)));
    td1.appendChild(row);
    tr.appendChild(td1);
    var td2 = e('td');
    td2.appendChild(legsCell(hasLegs ? g.left : null, 'left', label));
    tr.appendChild(td2);
    var td3 = e('td');
    td3.appendChild(legsCell(hasLegs ? g.right : null, 'right', label));
    tr.appendChild(td3);
    gbody.appendChild(tr);
  }
  gens.slice(0, limit).forEach(addRow);
  gtable.appendChild(gbody);
  gscroll.appendChild(gtable);
  wrap.appendChild(gscroll);
  wrap.appendChild(pager);

  function renderPager() {
    pager.textContent = '';
    if (gens.length <= limit) return;
    pager.appendChild(e('span', 'empty',
      'Showing ' + limit + ' of ' + gens.length + '.  '));
    var b = document.createElement('button');
    b.textContent = 'Show ' + Math.min(PAGE, gens.length - limit) + ' more';
    b.onclick = function () {
      var from = limit;
      limit = Math.min(gens.length, limit + PAGE);
      gens.slice(from, limit).forEach(addRow);
      renderPager();
    };
    pager.appendChild(b);
  }
  renderPager();
})();
