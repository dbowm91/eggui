(function () {
  var themes = {
    light: '#eef4f8',
    dark: '#000000',
    tidal: '#071014',
    plum: '#100b12',
    ember: '#100d0a',
    pine: '#08100d',
    azure: '#060a12',
    scarlet: '#140705',
    magenta: '#160719',
    lime: '#0b1104',
    paper: '#f4ecdc',
    mint: '#e9f5ef',
    blush: '#f9e9ed',
    slate: '#0d141c'
  };
  var name = 'dark';
  try {
    var stored = localStorage.getItem('eggui.theme');
    if (stored === 'system') {
      name = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
    } else if (stored && Object.prototype.hasOwnProperty.call(themes, stored)) {
      name = stored;
    }
  } catch (error) {
    name = 'dark';
  }
  document.documentElement.dataset.theme = name;
  document.documentElement.dataset.themeMode = name;
  var meta = document.querySelector('meta[name="theme-color"]');
  if (meta) meta.setAttribute('content', themes[name]);
})();
