(() => {
    let mode;
    try { mode = localStorage.getItem("molaris-appearance"); } catch {}
    if (["auto", "dark", "light"].includes(mode)) document.documentElement.dataset.mode = mode;
})();
