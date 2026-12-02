/**
 * VSCodium-Rust — Lightweight Progressive Enhancements
 * Zero frameworks. Handles mobile menu, interactive IDE tabs, command console,
 * copy-to-clipboard, and subtle pointer tilt on the Velocity Shard emblem.
 */

// 1. Accessible Mobile Navigation Drawer
const menuToggle = document.getElementById("menu-toggle");
const mobileMenu = document.getElementById("mobile-menu");

if (menuToggle && mobileMenu) {
  const closeMenu = () => {
    menuToggle.setAttribute("aria-expanded", "false");
    mobileMenu.hidden = true;
  };

  menuToggle.addEventListener("click", () => {
    const expanded = menuToggle.getAttribute("aria-expanded") === "true";
    menuToggle.setAttribute("aria-expanded", String(!expanded));
    mobileMenu.hidden = expanded;
  });

  mobileMenu.querySelectorAll("a").forEach((link) => {
    link.addEventListener("click", closeMenu);
  });

  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && !mobileMenu.hidden) {
      closeMenu();
      menuToggle.focus();
    }
  });
}

// Both previews use the same keyboard-accessible tab behavior.
document.querySelectorAll('[role="tablist"]').forEach((list) => {
  const tabs = Array.from(list.querySelectorAll('[role="tab"]'));

  function activate(selected) {
    for (const tab of tabs) {
      const active = tab === selected;
      const panel = document.getElementById(tab.getAttribute("aria-controls"));
      tab.classList.toggle("is-active", active);
      tab.setAttribute("aria-selected", String(active));
      tab.tabIndex = active ? 0 : -1;
      panel.hidden = !active;
    }
  }

  for (const [index, tab] of tabs.entries()) {
    tab.addEventListener("click", () => activate(tab));
    tab.addEventListener("keydown", (event) => {
      const moves = {
        ArrowRight: (index + 1) % tabs.length,
        ArrowLeft: (index - 1 + tabs.length) % tabs.length,
        Home: 0,
        End: tabs.length - 1,
      };
      if (!Object.hasOwn(moves, event.key)) return;
      event.preventDefault();
      const next = tabs[moves[event.key]];
      activate(next);
      next.focus();
    });
  }
});

// 3. Interactive Command Preview (Safe DOM node rendering)
const agentOutput = document.getElementById("agent-output");
const agentMessages = {
  lemonade: [
    "Lemonade listening on ",
    { strong: "127.0.0.1:13305" },
    " (AMD-first, local-only). Use 4-bit+ quants for reliable tool calling.",
  ],
  acp: [
    "ACP bridge ready · ",
    { strong: "Claude Code" },
    ", ",
    { strong: "Codex" },
    ", and ",
    { strong: "Gemini" },
    " available alongside the built-in local agent loop.",
  ],
  gates: [
    "Contributor checks cover ",
    { strong: "tests, formatting, lint, and dependency audits" },
    ". See the contribution guide for the verification steps.",
  ],
};

document.querySelectorAll(".agent-btn").forEach((btn) => {
  btn.addEventListener("click", () => {
    const key = btn.getAttribute("data-cmd");
    const parts = key ? agentMessages[key] : null;
    if (agentOutput && parts) {
      const nodes = parts.map((part) => {
        if (typeof part === "string") {
          return document.createTextNode(part);
        }
        const strong = document.createElement("strong");
        strong.textContent = part.strong;
        return strong;
      });
      agentOutput.replaceChildren(...nodes);
    }
  });
});

// Copy the visible command block.
const copyBtn = document.getElementById("copy-cmd-btn");
if (copyBtn) {
  let resetLabel;
  copyBtn.addEventListener("click", async () => {
    const panel = document.querySelector(".install-code:not([hidden])");
    if (!panel) return;

    clearTimeout(resetLabel);
    try {
      await navigator.clipboard.writeText(panel.textContent.trim());
      copyBtn.textContent = "Copied";
    } catch {
      const selection = globalThis.getSelection();
      if (selection) {
        const range = document.createRange();
        range.selectNodeContents(panel);
        selection.removeAllRanges();
        selection.addRange(range);
      }
      panel.focus();
      copyBtn.textContent = "Select to copy";
    }
    resetLabel = setTimeout(() => {
      copyBtn.textContent = "Copy commands";
    }, 1800);
  });
}

// 5. Subtle Cursor Spotlight & Velocity Shard 3D Tilt (respects reduced motion)
const canTilt = globalThis.matchMedia(
  "(hover: hover) and (pointer: fine) and (prefers-reduced-motion: no-preference)",
).matches;

if (canTilt) {
  document.querySelectorAll(".spotlight-card").forEach((card) => {
    card.addEventListener("pointermove", (event) => {
      const rect = card.getBoundingClientRect();
      card.style.setProperty("--mx", `${event.clientX - rect.left}px`);
      card.style.setProperty("--my", `${event.clientY - rect.top}px`);
    });
  });

  const shardStage = document.getElementById("shard-stage");
  if (shardStage) {
    shardStage.addEventListener("pointermove", (event) => {
      const rect = shardStage.getBoundingClientRect();
      const nx = (event.clientX - rect.left) / rect.width - 0.5;
      const ny = (event.clientY - rect.top) / rect.height - 0.5;
      shardStage.style.transform = `rotateX(${
        (-ny * 10).toFixed(2)
      }deg) rotateY(${(nx * 10).toFixed(2)}deg)`;
    });

    shardStage.addEventListener("pointerleave", () => {
      shardStage.style.transform = "rotateX(0deg) rotateY(0deg)";
    });
  }
}

// 6. Keep Footer Year Current
const yearEl = document.getElementById("current-year");
if (yearEl) {
  yearEl.textContent = String(new Date().getFullYear());
}
