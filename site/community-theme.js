try {
  document.documentElement.dataset.theme = localStorage.getItem("dovy-theme") || "dark";
} catch {}
