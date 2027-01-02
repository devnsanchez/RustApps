"""Fenêtre commune aux installations Windows. Les contrôles restent dans updater.py."""

import queue
import re
import threading
from typing import NamedTuple


class View(NamedTuple):
    title: str
    note: str = ""
    tone: str = "normal"
    action: str = ""
    progress: int | None = None  # -1 = opération sans durée connue
    can_cancel: bool = True
    retry: bool = False


def size(n):
    if n < 1048576:
        return f"{max(1, round(n / 1024)) if n else 0} Ko"
    return f"{n / 1048576:.1f} Mo".replace(".", ",")


def version_line(plan):
    if not plan:
        return "Windows x64"
    current = re.sub(r"^(\d+\.\d+\.\d+)\.0$", r"\1", plan.get("disk_version") or "")
    target = plan.get("version")
    if plan.get("current") or not target:
        return "Version " + current if current else "Windows x64"
    if current and current != target:
        version = f"{current}  →  {target}"
    else:
        version = f"Version {target}"
        if current == target and plan.get("commit"):
            version += "  ·  " + plan["commit"][:8]
    return version + "  ·  " + size(plan["size"])


def offer(plan):
    if plan["pending"]:
        return View("Installation déjà en cours", tone="wait")
    if not plan["version"]:
        return View("Aucune version Windows disponible", tone="wait", action="Réessayer", retry=True)
    if plan["current"]:
        return View("Application à jour", tone="success")
    first = plan.get("install") or plan.get("migration")
    notices = []
    if plan.get("migration"):
        notices.append("Vos profils seront conservés.")
    if plan["running"]:
        notice = {
            "dorion": "Quittez RustCord après votre appel.",
            "rustify": "Terminez votre écoute dans RustIfy.",
            "rustrecord": "Terminez vos enregistrements et vos exports, puis choisissez Quitter dans RustRecord.",
            "rustmeeter": ("Fermeture automatique après l’arrêt du mix." if plan.get("close_pid")
                           else "Terminez votre mix puis quittez RustMeeter."),
            "sillage": "Enregistrez votre travail puis quittez le navigateur.",
        }.get(plan["app"])
        if not notice:
            notice = ("Fermeture automatique au repos, puis relance." if plan.get("close_pid")
                      else "Quittez l’application pour continuer.")
        notices.append(notice)
    return View("Prête à installer" if first else "Mise à jour disponible", " ".join(notices),
                action="Installer" if first else "Mettre à jour")


def step_view(step, message, done=False, downloaded=None, total=None):
    if done:
        if "Redémarrez Windows" in message:
            return View("Redémarrage requis", message, "wait")
        reopen = "Réouverture non confirmée." if "non confirmée" in message else ""
        note = message if " · " in message else reopen
        return View("Installation terminée", note, "wait" if reopen else "success")
    if step == "Installation à la fermeture":
        return View("En attente", message, "wait")
    if (step == "Téléchargement" and type(total) is int and type(downloaded) is int
            and 0 <= downloaded <= total and total > 0):
        return View(step, f"{size(downloaded)} sur {size(total)}", progress=100 * downloaded // total)
    return View(step + "…", progress=-1, can_cancel=step not in ("Installation", "Réouverture", "Redémarrage requis"))


def failure(error):
    # Une exception système peut contenir un chemin de profil et l'intégralité
    # de la sortie d'un installateur. Le dialogue doit rester utilisable.
    message = str(error).strip()
    if not isinstance(error, RuntimeError) or not message or len(message) > 180 or re.search(r"[/\\\r\n]", message):
        message = "Vérifiez la connexion et l’installation, puis réessayez."
    return View("Opération interrompue", message, "error", "Réessayer", retry=True)


def show(name, icon, check, install, initial):
    import tkinter as tk
    from tkinter import ttk

    root = tk.Tk()
    root.title(f"{name} · RustPilot")
    root.resizable(True, False)
    scale = root.winfo_fpixels("1i") / 96

    def px(value):
        return max(1, round(value * scale))

    bg, surface, edge = "#111419", "#191D23", "#303740"
    fg, sub, accent = "#F2F5F8", "#AAB5C2", "#92C8F6"
    colors = {"normal": accent, "success": "#79DCB1", "wait": "#FFD180", "error": "#FF9D9F"}
    root.configure(bg=bg)
    root.columnconfigure(0, minsize=px(454), weight=1)
    root.minsize(px(454), 1)
    style = ttk.Style(root)
    style.theme_use("clam")
    style.configure("Update.Horizontal.TProgressbar", troughcolor=edge, background=accent,
                    lightcolor=accent, darkcolor=accent, bordercolor=edge, thickness=px(6))
    for kind, base, hover, pressed, ink in (
        ("Quiet.TButton", bg, "#242A32", "#191D23", fg),
        ("Accent.TButton", accent, "#B3DBFF", "#79B1E2", "#101B25"),
    ):
        style.configure(kind, font=("Segoe UI Semibold", 10), padding=(px(17), px(8)), width=0,
                        relief="flat", borderwidth=1, foreground=ink, focuscolor=ink)
        fill = [("pressed", pressed), ("active", hover), ("!active", base)]
        style.map(kind, background=fill, bordercolor=fill, lightcolor=fill, darkcolor=fill)

    def label(parent, text="", *, font=("Segoe UI", 10), color=sub):
        return tk.Label(parent, text=text, anchor="w", justify="left", font=font, fg=color,
                        bg=parent["bg"], padx=0, pady=0, borderwidth=0, wraplength=px(350))

    header = tk.Frame(root, bg=bg)
    header.grid(row=0, column=0, sticky="ew", padx=px(24), pady=px(22))
    header.columnconfigure(1, weight=1)
    try:
        original = tk.PhotoImage(file=str(icon))
        root.iconphoto(False, original)
        logo = original.subsample(max(1, round(original.width() / px(48))))
        badge = tk.Label(header, image=logo, bg=bg, borderwidth=0)
    except tk.TclError:
        badge = label(header, name[:1], font=("Segoe UI Semibold", 20), color=accent)
        badge.configure(bg="#28323C", width=3, anchor="center")
    badge.grid(row=0, column=0, rowspan=2, padx=(0, px(16)))
    label(header, name, font=("Segoe UI Semibold", 17), color=fg).grid(row=0, column=1, sticky="ew")
    version = label(header)
    version.grid(row=1, column=1, sticky="ew", pady=(px(3), 0))

    # Même axe pour le libellé, le conseil éventuel et la barre de progression.
    body = tk.Frame(root, bg=surface, padx=px(24), pady=px(18))
    body.grid(row=1, column=0, sticky="ew")
    body.columnconfigure(1, weight=1)
    glyph = label(body, font=("Segoe UI Symbol", 13))
    glyph.grid(row=0, column=0, padx=(0, px(10)))
    title = label(body, font=("Segoe UI Semibold", 11), color=fg)
    title.grid(row=0, column=1, sticky="ew")
    number = label(body, font=("Segoe UI Semibold", 11), color=accent)
    number.grid(row=0, column=2, sticky="e")
    note = label(body)
    note.grid(row=1, column=1, columnspan=2, sticky="ew", pady=(px(5), 0))
    bar = ttk.Progressbar(body, style="Update.Horizontal.TProgressbar", maximum=100, length=px(280))
    bar.grid(row=2, column=1, columnspan=2, sticky="ew", pady=(px(12), px(2)))
    footer = tk.Frame(root, bg=bg)
    footer.grid(row=2, column=0, sticky="ew", padx=px(20), pady=px(16))
    footer.columnconfigure(0, weight=1)
    messages = queue.Queue()
    cancel = threading.Event()
    busy = False
    plan = initial
    view = None

    def close():
        if not busy:
            root.destroy()
        elif view.can_cancel:
            cancel.set()
            draw(View("Annulation…", progress=-1, can_cancel=False))

    root.protocol("WM_DELETE_WINDOW", close)
    dismiss = ttk.Button(footer, style="Quiet.TButton", command=close)
    dismiss.grid(row=0, column=1, sticky="e")
    primary = ttk.Button(footer, style="Accent.TButton")
    primary.grid(row=0, column=2, padx=(px(8), 0))

    def draw(new):
        nonlocal view
        previous, view = view, new
        version.configure(text=version_line(plan))
        glyph.configure(text={"success": "✓", "wait": "◷", "error": "!"}.get(
            view.tone, "↓" if view.action else "↻"), fg=colors[view.tone])
        title.configure(text=view.title)
        note.configure(text=view.note, fg=sub if view.tone == "normal" else colors[view.tone])
        if view.note:
            note.grid()
        else:
            note.grid_remove()
        value = view.progress
        number.configure(text=f"{value} %" if value is not None and value >= 0 else "")
        if previous and previous.progress == -1 and value != -1:
            bar.stop()
        if value is None:
            bar.grid_remove()
        else:
            bar.grid()
            if value >= 0:
                bar.configure(mode="determinate", value=value)
            elif not previous or previous.progress != -1:
                bar.configure(mode="indeterminate", value=0)
                bar.start(22)
        if view.action:
            primary.configure(text=view.action, command=work if view.retry
                              else lambda confirmed=plan: work(confirmed))
            primary.grid()
        else:
            primary.grid_remove()
        dismiss.configure(text="Annuler" if busy else "Plus tard" if view.action else "Fermer",
                          state="disabled" if busy and not view.can_cancel else "normal")

    def work(confirmed=None):
        nonlocal busy, plan
        if busy:
            return
        busy = True
        plan = confirmed
        draw(View("Vérification…" if confirmed else "Recherche de mises à jour…", progress=-1))

        def worker():
            try:
                if confirmed is None:
                    messages.put(("plan", check()))
                else:
                    install(confirmed, lambda *args: messages.put(("step", args)), cancel)
            except Exception as exc:
                messages.put(("error", failure(exc)))
            finally:
                messages.put(("end", None))
        threading.Thread(target=worker).start()

    def poll():
        nonlocal busy, plan
        while not messages.empty():
            event, value = messages.get_nowait()
            if event == "end":
                busy = False
                if cancel.is_set():
                    root.destroy()
                    return
                draw(view)
            elif cancel.is_set():
                continue
            elif event == "error":
                draw(value)
            elif event == "plan":
                plan = value
                draw(offer(plan))
            elif event == "step":
                if len(value) >= 3 and value[2]:
                    plan = dict(plan, current=True, disk_version=plan["version"])
                draw(step_view(*value))
        root.after(80, poll)

    if initial is None:
        work()
    else:
        draw(offer(initial))
    poll()
    root.mainloop()
