(function () {
  var mode = 'system';
  try {
    var stored = localStorage.getItem('eggui.theme');
    if (stored === 'light' || stored === 'dark' || stored === 'system') mode = stored;
  } catch (error) {
    mode = 'system';
  }
  var dark = mode === 'dark' || (mode === 'system' && window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches);
  document.documentElement.dataset.theme = dark ? 'dark' : 'light';
  document.documentElement.dataset.themeMode = mode;
  var meta = document.querySelector('meta[name="theme-color"]');
  if (meta) meta.setAttribute('content', dark ? '#12110F' : '#FAF8F3');
})();
