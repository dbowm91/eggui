(function () {
  var themes = {
    light: '#eef4f8',
    dark: '#0b0d10',
    'cyber-red': '#0b0406',
    'cyber-green': '#030906',
    'cyber-blue': '#03060d'
  };
  var name = 'cyber-blue';
  try {
    var stored = localStorage.getItem('eggui.theme');
    if (stored === 'system') {
      name = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
    } else if (stored && Object.prototype.hasOwnProperty.call(themes, stored)) {
      name = stored;
    }
  } catch (error) {
    name = 'cyber-blue';
  }
  document.documentElement.dataset.theme = name;
  document.documentElement.dataset.themeMode = name;
  var meta = document.querySelector('meta[name="theme-color"]');
  if (meta) meta.setAttribute('content', themes[name]);
})();
