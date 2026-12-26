// Without JavaScript the links lead to three ordinary, playable figures.
const chapters = document.querySelectorAll("nav a");
function selectChapter() {
  const current = [...chapters].find(link => link.hash === location.hash)
    || document.querySelector("nav [aria-current]") || chapters[0];
  for (const link of chapters) {
    const figure = document.querySelector(link.hash);
    figure.hidden = link !== current;
    if (figure.hidden) {
      figure.querySelector("video").pause();
      link.removeAttribute("aria-current");
    } else {
      link.setAttribute("aria-current", "step");
    }
  }
}

for (const link of chapters) {
  link.addEventListener("click", event => {
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    history.replaceState(null, "", link.hash);
    selectChapter();
  });
}
window.addEventListener("hashchange", selectChapter);
selectChapter();

const toggle = document.querySelector("#theme");
function setTheme(theme) {
  document.documentElement.dataset.theme = theme;
  toggle.title = theme === "dark" ? "Switch to light mode" : "Switch to dark mode";
  toggle.setAttribute("aria-label", toggle.title);
}

let theme = "dark";
try {
  if (localStorage.getItem("nitidus-theme") === "light") theme = "light";
} catch {
  // Storage may be disabled for local files.
}
setTheme(theme);
toggle.hidden = false;
toggle.addEventListener("click", () => {
  theme = theme === "dark" ? "light" : "dark";
  setTheme(theme);
  try {
    localStorage.setItem("nitidus-theme", theme);
  } catch {
    // Keep the selection for this visit.
  }
});
