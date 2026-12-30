(() => {
  "use strict";
  const $ = (s, root = document) => root.querySelector(s);
  const $$ = (s, root = document) => Array.from(root.querySelectorAll(s));
  const el = (name, text) => {
    const node = document.createElement(name);
    if (text != null) node.textContent = text;
    return node;
  };
  const theme = $("#theme"), html = document.documentElement;
  const modes = ["auto", "light", "dark"];
  function updateMode(mode) {
    html.dataset.mode = mode;
    const label = "Theme is " + (mode === "auto" ? "system" : mode) + ". Change theme";
    theme.setAttribute("aria-label", label);
    theme.title = label;
  }
  updateMode(html.dataset.mode);
  theme.onclick = () => {
    const mode = modes[(modes.indexOf(html.dataset.mode) + 1) % modes.length];
    updateMode(mode);
    try { localStorage.setItem("molaris-appearance", mode); } catch {}
  };

  const menu = $("#menu"), veil = $(".veil"), close = $("#closemenu");
  function toggleDrawer(open) {
    document.body.classList.toggle("open", open);
    veil.hidden = !open;
    menu.setAttribute("aria-expanded", String(open));
    $("#article").inert = open;
    if (open) close.focus();
    else menu.focus({preventScroll:true});
  }
  menu.onclick = () => toggleDrawer(veil.hidden);
  close.onclick = veil.onclick = () => toggleDrawer(false);
  window.addEventListener("resize", () => {
    if (window.innerWidth > 865 && !veil.hidden) toggleDrawer(false);
  });
  const current = $("#chapters [aria-current=page]");
  if (current) {
    const parent = $(".chapters-inner");
    if (current.offsetTop > parent.clientHeight - 60) parent.scrollTop = current.offsetTop - parent.clientHeight / 2;
  }
  const sections = $$("article h2"), links = $$(".toc>a");
  const sync = () => {
    let i = 0;
    sections.forEach((node, index) => { if (node.getBoundingClientRect().top < 144) i = index; });
    if (window.scrollY + window.innerHeight >= html.scrollHeight - 10) i = sections.length - 1;
    links.forEach((a, index) => a.classList.toggle("in-view", index === i));
  };
  window.addEventListener("scroll", sync, {passive:true});
  window.addEventListener("load", sync);
  sync();

  for (const b of $$(".code button")) b.onclick = async () => {
    const code = $("code", b.parentNode);
    try {
      await navigator.clipboard.writeText(code.textContent.trimEnd());
      b.classList.add("done");
      b.title = "Copied";
      setTimeout(() => { b.classList.remove("done"); b.title = "Copy code"; }, 1600);
    } catch {
      const selection = window.getSelection(), range = document.createRange();
      range.selectNodeContents(code); selection.removeAllRanges(); selection.addRange(range);
      b.title = "Use your system copy shortcut";
    }
  };
  const photo = $("#photo");
  for (const b of $$(".shot")) b.onclick = () => {
    const original = $("img", b);
    const preview = $("img", photo);
    preview.src = original.src; preview.alt = original.alt;
    $("p", photo).textContent = original.alt;
    photo.showModal();
  };
  $("img", photo).onclick = () => photo.close();
  $$(".swipe").forEach(box => {
    const slider = $("input", box);
    slider.oninput = () => box.style.setProperty("--pos", slider.value + "%");
    slider.oninput();
  });

  const search = $("#search"), q = $("#query"), results = $("#matches");
  let chosen = 0;
  const normalize = text => text.toLowerCase().replaceAll("×","x").replace(/[.\-_\/]/g," ").trim();
  const pages = window.molarisPages || [];
  const ranked = pages.map(r => ({r, title: normalize(r.title), page:normalize(r.page), text:normalize(r.body)}));
  function choose(index, reveal=true) {
    const items = $$("a", results);
    if (!items.length) return;
    chosen = (index + items.length) % items.length;
    items.forEach((a, i) => a.classList.toggle("selected", chosen === i));
    if (reveal) items[chosen].scrollIntoView({block:"nearest"});
  }
  function paintResults() {
    const term = normalize(q.value), words = term.split(/\s+/).filter(Boolean);
    let hits;
    if (!words.length) hits = pages.filter(p => !p.url.includes("#"));
    else hits = ranked.map(({r,title,page,text}) => {
      let points = title.startsWith(term) ? 25 : 0;
      for (const w of words) {
        if (title.includes(w)) points += 10;
        else if (page.includes(w)) points += 5;
        else if (text.includes(w)) points += 1;
        else return null;
      }
      return {r,points};
    }).filter(Boolean).sort((a,b) => b.points-a.points).map(item=>item.r);
    results.replaceChildren();
    if (!hits.length) results.append(el("p","No matching chapter. Try “FDI”, “mesh” or “shortcuts”."));
    hits.slice(0,20).forEach((r,i) => {
      const a = el("a"); a.href = r.url;
      a.append(el("small", r.group + (r.title !== r.page ? " / " + r.page : "")), el("strong",r.title));
      if (words.length && r.body) {
        const match = normalize(r.title).includes(words[0]) ? 0 : normalize(r.body).indexOf(words[0]);
        const start = match <= 54 ? 0 : r.body.lastIndexOf(" ", match-26)+1;
        const end = r.body.length <= start+140 ? r.body.length : r.body.lastIndexOf(" ",start+140);
        const snippet = r.body.slice(start,end>start ? end : start+140);
        a.append(el("p",(start?"…":"")+snippet+(r.body.length>start+snippet.length?"…":"")));
      }
      a.onpointermove = () => choose(i,false);
      a.onclick = () => search.close();
      results.append(a);
    });
    results.scrollTop=0;
    choose(0,false);
  }
  function openSearch() {
    if (!veil.hidden) toggleDrawer(false);
    q.value=""; paintResults();
    if (!search.open) search.showModal();
    q.focus();
  }
  $("#find").onclick = openSearch;
  q.oninput = paintResults;
  q.onkeydown = event => {
    if (!["Enter","ArrowDown","ArrowUp"].includes(event.key)) return;
    event.preventDefault();
    if (event.key === "Enter") $$("a", results)[chosen]?.click();
    else choose(chosen + (event.key === "ArrowDown" ? 1 : -1));
  };
  document.addEventListener("keydown", event => {
    if (!veil.hidden && event.key === "Escape") toggleDrawer(false);
    if (search.open || photo.open || event.target.closest("input,textarea,select")) return;
    if (event.key === "/" || ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k")) {
      event.preventDefault(); openSearch();
    }
  });
  for (const dialog of [search,photo]) dialog.onclick = e => {
    if (e.target !== dialog) return;
    const r = dialog.getBoundingClientRect();
    if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) dialog.close();
  };

  const chart = $(".chart");
  if (chart) {
    const answer = el("output"), buttons = new Map();
    const names = ["", "central incisor", "lateral incisor", "canine", "first premolar", "second premolar", "first molar", "second molar", "third molar"];
    const primary = ["", ...names.slice(1,4), "first molar", "second molar"];
    const positions = ["upper right", "upper left", "lower left", "lower right"];
    const sides = el("div"); sides.className = "ruled";
    sides.append(el("span","Patient’s right"),el("span","Patient’s left"));
    chart.replaceChildren(sides);
    const explain = id => {
      const quadrant = Math.floor(id/10), child = quadrant>4, digit = id%10;
      const target = child ? id-40 : id+40;
      const info = (child ? "Primary " : "Permanent ") + (child?primary:names)[digit];
      const place = positions[(quadrant-1)%4];
      const other = digit>5 ? "This permanent molar has no primary predecessor." :
        (child ? "The usual permanent successor is " : "The usual primary predecessor is ") + target +
        " (" + (child ? names : primary)[digit] + ").";
      answer.replaceChildren(el("strong", "FDI "+id+" · "+info+" · "+place), el("span",other));
      buttons.forEach((b,n) => b.setAttribute("aria-pressed",String(n===id)));
    };
    for (const [right,left,n] of [[1,2,8],[5,6,5],[8,7,5],[4,3,8]]) {
      const row = el("div"); row.className="row";
      let half;
      for (let i=0;i<16;i++) {
        if (i===0 || i===8) {
          half=el("div"); half.className="half";
          const pos=positions[((i===0?right:left)-1)%4];
          half.dataset.caption=pos[0].toUpperCase()+pos.slice(1)+(n===5?" · Primary":" · Permanent");
          half.setAttribute("role","group");
          half.setAttribute("aria-label",half.dataset.caption);
          row.append(half);
        }
        const d=i<8 ? 8-i : i-7;
        if (d>n) { half.append(el("span")); continue; }
        const id = (i<8?right:left)*10+d, b=el("button",String(id));
        b.type="button"; b.className = n===5 ? "baby" : "adult";
        b.setAttribute("aria-label","FDI "+id);
        b.onclick=()=>explain(id);
        buttons.set(id,b); half.append(b);
      }
      chart.append(row);
    }
    chart.append(answer); explain(55);
  }
})();
