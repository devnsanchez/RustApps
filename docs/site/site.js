"use strict";

const cards = [...document.querySelectorAll("article[data-category]")];
const buttons = document.querySelectorAll("[data-filter]");
const languageLinks = document.querySelectorAll(".language a");
const counter = document.getElementById("count");

function filterApps(category) {
  for (const button of buttons) {
    button.setAttribute("aria-pressed", String(button.dataset.filter === category));
  }
  for (const app of cards) {
    app.hidden = category !== "all" && app.dataset.category !== category;
  }
  const total = cards.filter(app => !app.hidden).length;
  counter.textContent = total + (document.documentElement.lang === "fr" ? " applications affichées" : " apps shown");
}

function reveal(hash) {
  const app = cards.find(card => "#" + card.id === hash);
  if (!app) return;
  if (app.hidden) filterApps("all");
  app.querySelector("details").open = true;
}

function updateLinks() {
  const hash = document.getElementById(location.hash.slice(1)) ? location.hash : "";
  for (const link of languageLinks) link.hash = hash;
  reveal(hash);
}

for (const button of buttons) {
  button.addEventListener("click", () => {
    filterApps(button.dataset.filter);
    const target = document.getElementById(location.hash.slice(1));
    if (target?.hidden) {
      history.replaceState(null, "", "#apps");
      updateLinks();
    }
  });
}
document.querySelector(".filters").hidden = false;
for (const link of document.querySelectorAll(".orbit a")) {
  link.addEventListener("click", () => reveal(link.hash));
}

window.addEventListener("hashchange", updateLinks);
updateLinks();
