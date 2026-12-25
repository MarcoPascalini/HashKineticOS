/* HashKineticOS — Website Interactive Helpers */
(function () {
  // Mobile nav toggle
  const toggle = document.querySelector(".nav-toggle");
  const navLinks = document.querySelector(".nav-links");
  if (toggle && navLinks) {
    toggle.addEventListener("click", () => {
      const open = navLinks.classList.toggle("open");
      toggle.setAttribute("aria-expanded", String(open));
    });
  }

  // Screenshot gallery tabs
  const tabButtons = document.querySelectorAll("[data-tab]");
  const panels = document.querySelectorAll("[data-panel]");
  tabButtons.forEach((btn) => {
    btn.addEventListener("click", () => {
      const target = btn.getAttribute("data-tab");
      tabButtons.forEach((b) => {
        const active = b === btn;
        b.classList.toggle("active", active);
        b.setAttribute("aria-selected", String(active));
      });
      panels.forEach((p) =>
        p.classList.toggle("active", p.getAttribute("data-panel") === target)
      );
    });
  });

  // Lightbox modal for zoomable images
  const lightbox = document.getElementById("lightbox");
  const lightboxImg = document.getElementById("lightbox-img");
  const lightboxClose = document.getElementById("lightbox-close");
  let lastFocused = null;
  if (lightbox && lightboxImg) {
    const openBox = (img) => {
      lastFocused = document.activeElement;
      lightboxImg.src = img.getAttribute("src") || "";
      lightboxImg.alt = img.getAttribute("alt") || "Screenshot preview";
      lightbox.classList.add("open");
      if (lightboxClose) lightboxClose.focus();
    };
    document.querySelectorAll("[data-zoom]").forEach((img) => {
      img.addEventListener("click", () => openBox(img));
      img.addEventListener("keydown", (e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          openBox(img);
        }
      });
    });

    const closeBox = () => {
      lightbox.classList.remove("open");
      if (lastFocused && typeof lastFocused.focus === "function") lastFocused.focus();
    };
    if (lightboxClose) lightboxClose.addEventListener("click", closeBox);
    lightbox.addEventListener("click", (e) => {
      if (e.target === lightbox) closeBox();
    });
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && lightbox.classList.contains("open")) closeBox();
    });
  }

  // Copy-to-clipboard buttons
  document.querySelectorAll("[data-copy]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const text = btn.getAttribute("data-copy") || "";
      const original = btn.textContent;
      try {
        if (navigator.clipboard && navigator.clipboard.writeText) {
          await navigator.clipboard.writeText(text);
        } else {
          const ta = document.createElement("textarea");
          ta.value = text;
          ta.style.position = "fixed";
          ta.style.opacity = "0";
          document.body.appendChild(ta);
          ta.select();
          document.execCommand("copy");
          document.body.removeChild(ta);
        }
        btn.textContent = "Copied!";
        setTimeout(() => {
          btn.textContent = original;
        }, 1600);
      } catch (_) {
        btn.textContent = "Copy failed";
        setTimeout(() => {
          btn.textContent = original;
        }, 1600);
      }
    });
  });

  // Subtle scroll reveal
  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const reveals = document.querySelectorAll(".reveal");
  if (reduced || !("IntersectionObserver" in window)) {
    reveals.forEach((el) => el.classList.add("visible"));
  } else {
    const io = new IntersectionObserver(
      (entries) => {
        entries.forEach((entry) => {
          if (entry.isIntersecting) {
            entry.target.classList.add("visible");
            io.unobserve(entry.target);
          }
        });
      },
      { threshold: 0.1 }
    );
    reveals.forEach((el) => io.observe(el));
  }
})();

// Reading progress bar & Back-to-Top button
(function () {
  const bar = document.createElement("div");
  bar.id = "scroll-progress";
  document.body.appendChild(bar);

  const btn = document.createElement("button");
  btn.id = "back-to-top";
  btn.type = "button";
  btn.setAttribute("aria-label", "Back to top");
  btn.innerHTML = "&#8593;";
  document.body.appendChild(btn);

  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  btn.addEventListener("click", () => {
    window.scrollTo({ top: 0, behavior: reduced ? "auto" : "smooth" });
  });

  const onScroll = () => {
    const doc = document.documentElement;
    const max = doc.scrollHeight - doc.clientHeight;
    const pct = max > 0 ? Math.min(100, (window.scrollY / max) * 100) : 0;
    bar.style.width = pct + "%";
    btn.classList.toggle("show", window.scrollY > 420);
  };
  window.addEventListener("scroll", onScroll, { passive: true });
  onScroll();
})();

// Form confirmation banner & Easy Share bar
(function () {
  const params = new URLSearchParams(window.location.search);
  const main = document.querySelector("main");
  if (main && (params.get("subscribed") === "1" || params.get("sent") === "1")) {
    const banner = document.createElement("div");
    banner.className = "toast-banner";
    const msg =
      params.get("subscribed") === "1"
        ? "Thank you for subscribing! Check your inbox if asked to confirm, and you're on the HashKineticOS updates list."
        : "Message sent! Marco PASCALINI will reply to your inquiry shortly.";
    banner.innerHTML = `<span>${msg}</span><button type="button" class="toast-close" aria-label="Dismiss">&times;</button>`;
    banner.querySelector(".toast-close").addEventListener("click", () => banner.remove());
    main.prepend(banner);
  }

  const footer = document.querySelector("footer");
  if (footer && !document.querySelector(".share-strip")) {
    const url = encodeURIComponent(window.location.href.split("?")[0]);
    const title = encodeURIComponent(document.title);
    const strip = document.createElement("section");
    strip.className = "glass share-strip";
    strip.setAttribute("aria-label", "Share this page");
    strip.innerHTML = `
      <div>
        <h3>Share HashKineticOS</h3>
        <p>Help spread the word about independent, telemetry-free computing.</p>
      </div>
      <div class="share-buttons">
        <a class="share-btn" href="https://twitter.com/intent/tweet?text=${title}&url=${url}" target="_blank" rel="noopener noreferrer">X / Twitter</a>
        <a class="share-btn" href="https://www.linkedin.com/sharing/share-offsite/?url=${url}" target="_blank" rel="noopener noreferrer">LinkedIn</a>
        <a class="share-btn" href="https://www.reddit.com/submit?url=${url}&title=${title}" target="_blank" rel="noopener noreferrer">Reddit</a>
        <a class="share-btn" href="https://news.ycombinator.com/submitlink?u=${url}&t=${title}" target="_blank" rel="noopener noreferrer">Hacker News</a>
        <a class="share-btn" href="https://wa.me/?text=${title}%20${url}" target="_blank" rel="noopener noreferrer">WhatsApp</a>
        <a class="share-btn" href="mailto:?subject=${title}&body=${url}">Email</a>
        <button class="share-btn" type="button" id="share-copy-btn">Copy Link</button>
      </div>
    `;
    const copyBtn = strip.querySelector("#share-copy-btn");
    copyBtn.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(window.location.href.split("?")[0]);
        copyBtn.textContent = "Copied!";
        setTimeout(() => (copyBtn.textContent = "Copy Link"), 1600);
      } catch (_) {}
    });
    if (navigator.share) {
      const nativeBtn = document.createElement("button");
      nativeBtn.className = "share-btn";
      nativeBtn.type = "button";
      nativeBtn.textContent = "Share...";
      nativeBtn.addEventListener("click", () => {
        navigator.share({ title: document.title, url: window.location.href.split("?")[0] }).catch(() => {});
      });
      strip.querySelector(".share-buttons").appendChild(nativeBtn);
    }
    footer.parentNode.insertBefore(strip, footer);
  }
})();
