#include <src/plugins/PluginAPI.hpp>
#include <src/desktop/state/FocusState.hpp>
#include <src/desktop/state/ViewState.hpp>
#include <src/desktop/state/WindowState.hpp>
#include <src/desktop/view/window/Window.hpp>
#include <src/desktop/view/LayerSurface.hpp>
#include <src/desktop/view/Popup.hpp>
#include <src/layout/target/WindowTarget.hpp>
#include <src/protocols/core/Compositor.hpp>
#include <src/protocols/PointerConstraints.hpp>
#include <src/state/MonitorState.hpp>
#include <src/helpers/MiscFunctions.hpp>
#include <src/ipc/s2/S2.hpp>
#include <src/managers/SessionLockManager.hpp>
#define private public
#include <src/protocols/core/Seat.hpp>
#include <src/managers/SeatManager.hpp>
#include <src/protocols/core/DataDevice.hpp>
#include <src/protocols/RelativePointer.hpp>
#include <src/keybinds/Manager.hpp>
#include <src/xwayland/XWayland.hpp>
#include <src/xwayland/XWM.hpp>
#include <src/xwayland/XSurface.hpp>
#undef private
#define protected public
#include <src/render/Renderer.hpp>
#undef protected
#include <src/render/Context.hpp>
#include <src/render/WindowRenderPresentation.hpp>
#include <src/desktop/view/window/WindowPresentation.hpp>
#include <src/Compositor.hpp>
#include <src/managers/input/InputManager.hpp>
#include <src/desktop/state/GlobalWindowController.hpp>
#include <src/layout/LayoutManager.hpp>
#include <glib.h>
#include <linux/input-event-codes.h>
#include <sys/mman.h>
#include <unistd.h>
#include <map>
#include <set>
#include <sstream>

using namespace Desktop;
using namespace Desktop::View;
using Surface = SP<CWLSurfaceResource>;
using Seat = SP<CWLSeatResource>;

static struct {
    Vector2D pos, local;
    WP<CWLSurfaceResource> pointer, keyboard, userGrab, grab;
    WP<CWLSeatResource> keySeat;
    WP<CXWaylandSurface> previousX, agentX;
    CHyprSignalListener draw;
    PHLWINDOWREF pointed, focused;
    PHLLSREF layer, menu;
    std::set<uint32_t> keys, buttons, userButtons, userKeys;
    std::set<pid_t> owners;
    std::set<uint64_t> mine;
    uint64_t lastRequest = 0, lastKey = 0, opening = 0, awaiting = 0, escape = 0, tap = 0;
    uint32_t talkKey = KEY_RIGHTCTRL;
    bool talking = false, latched = false, alone = false, locked = false;
    wl_event_source *hold, *timeout, *painter;
    /// Windows the agent works in, and until when.
    std::map<uint64_t, uint64_t> awake;
    xkb_state* us;
    std::string plain, staged;
    std::vector<int> sequence;
    uint64_t mapAt = 0;
    bool foreign = false;
    SP<IPC::Socket1::SCommand> command;
    CHyprSignalListener key, button, move, focus, lock, unlock, early, open;
} a;

static uint64_t now() { return Time::millis(Time::steadyNow()); }
static Surface user() { return g_pSeatManager->m_state.keyboardFocus.lock(); }
static Seat seat(Surface s) { return s ? g_pSeatManager->seatResourceForClient(s->client()) : nullptr; }
static bool same(Surface s, Surface t) { return s && t && s->client() == t->client(); }
static bool busy(Surface s) { return (same(s, user()) && now() - a.lastKey < 800) || same(s, a.userGrab.lock()); }
static void event(std::string data) { IPC::Socket2::sock()->postEvent({"flamewake", data}); }

static uint32_t mods() {
    uint32_t m = 0;
    for (auto k : a.keys) {
        if (k == KEY_LEFTSHIFT || k == KEY_RIGHTSHIFT) m |= 1;
        if (k == KEY_LEFTCTRL || k == KEY_RIGHTCTRL) m |= 4;
        if (k == KEY_LEFTALT || k == KEY_RIGHTALT) m |= 8;
        if (k == KEY_LEFTMETA || k == KEY_RIGHTMETA) m |= 64;
    }
    return m;
}

static void keymap(Seat seat, const std::string& map) {
    int fd = memfd_create("flamewake", MFD_CLOEXEC);
    if (write(fd, map.c_str(), map.size() + 1) > 0)
        for (auto& r : seat->m_keyboards) if (r) {
            r->m_resource->sendKeymap(WL_KEYBOARD_KEYMAP_FORMAT_XKB_V1, fd, map.size() + 1);
            r->sendMods(mods(), 0, 0, 0);
        }
    close(fd);
}

static void key(uint32_t c, bool down) {
    if (down) a.keys.insert(c); else a.keys.erase(c);
    if (a.keySeat) for (auto& r : a.keySeat->m_keyboards) if (r) {
        r->sendKey(now(), c, down ? WL_KEYBOARD_KEY_STATE_PRESSED : WL_KEYBOARD_KEY_STATE_RELEASED);
        r->sendMods(mods(), 0, 0, 0);
    }
}

static void leave() {
    auto u = user();
    auto kb = g_pSeatManager->m_keyboard.lock();
    if (a.keySeat) for (auto& r : a.keySeat->m_keyboards) if (r) {
        bool back = u && a.keySeat->client() == u->client();
        if (r->m_currentSurface != u && r->m_currentSurface == a.keyboard) r->sendLeave();
        r->m_lastKeymap.clear();
        r->sendKeymap(kb);
        if (back && kb) {
            const auto& pressed = g_pInputManager->getKeysFromAllKBs();
            wl_array held{pressed.size() * sizeof(uint32_t), 0, (void*)pressed.data()};
            r->sendEnter(u, &held);
            auto m = kb->m_modifiersState;
            r->sendMods(m.depressed, m.latched, m.locked, m.group);
        }
    }
    if (a.agentX && g_pXWayland->m_wm->m_focusedSurface == a.agentX)
        g_pXWayland->m_wm->activateSurface(a.previousX.lock(), true);
    a.agentX.reset();
    a.previousX.reset();
    if (validMapped(a.focused) && a.focused != focusState()->window() && !a.focused->backend().isX11())
        a.focused->backend().setActive(false);
    a.keySeat.reset();
    a.keyboard.reset();
    a.focused.reset();
}

static void focus(Surface s, PHLWINDOW w) {
    if (s == a.keyboard && a.keySeat) return;
    leave();
    a.keyboard = s;
    a.focused = w;
    auto target = seat(s);
    if (!target) return;
    a.keySeat = target;
    if (w && w->backend().isX11()) {
        a.previousX = g_pXWayland->m_wm->m_focusedSurface;
        // Hyprland may remember a focus that the X server refused while the window was still opening.
        g_pXWayland->m_wm->m_focusedSurface.reset();
        w->backend().setActive(true);
        a.agentX = g_pXWayland->m_wm->m_focusedSurface;
    } else if (w && w != focusState()->window()) w->backend().setActive(true);
    wl_array held{};
    for (auto& r : target->m_keyboards) if (r) {
        if (r->m_currentSurface != s) r->sendLeave();
        r->sendEnter(s, &held);
    }
    keymap(target, a.plain);
    a.foreign = false;
    a.staged.clear();
    a.mapAt = now();
}

// Letters of any language: a keymap in which the keys of a US keyboard carry exactly the characters of this text.
// Returns how many bytes of the text fit.
static size_t install(const std::string& text, size_t start, std::vector<int>& sequence) {
    static const int safe[] = {16,17,18,19,20,21,22,23,24,25,26,27,30,31,32,33,34,35,36,37,38,39,40,
                               44,45,46,47,48,49,50,51,52,53,2,3,4,5,6,7,8,9,10,11,12,13,41,43,57};
    std::map<gunichar, int> codes;
    std::string names, symbols;
    while (start < text.size()) {
        auto p = text.data() + start;
        auto c = g_utf8_get_char(p);
        if (!codes.contains(c)) {
            if (codes.size() == std::size(safe)) break;
            int n = c == '\n' ? KEY_ENTER : c == '\t' ? KEY_TAB : safe[codes.size()];
            codes[c] = n;
            auto sym = c == '\n' ? "Return" : c == '\t' ? "Tab" : std::format("U{:04X}", c);
            names += std::format("<K{}> = {};\n", n, n + 8);
            symbols += std::format("key <K{}> {{[{}]}};\n", n, sym);
        }
        sequence.push_back(codes[c]);
        start += g_utf8_next_char(p) - p;
    }
    keymap(a.keySeat.lock(), "xkb_keymap { xkb_keycodes \"a\" {minimum=8; maximum=255;" + names +
        "}; xkb_types \"a\" {include \"complete\"}; xkb_compatibility \"a\" {include \"complete\"}; xkb_symbols \"a\" {" + symbols + "}; };");
    return start;
}

static void typeText(const std::string& text) {
    for (size_t start = 0; start < text.size();) {
        std::vector<int> sequence;
        start = install(text, start, sequence);
        for (int n : sequence) { key(n, true); key(n, false); }
    }
    keymap(a.keySeat.lock(), a.plain);
}

// X11 programs read a new keymap some time after it was sent, so it needs rest before and after use.
// "later": ask the same again in a moment.
static std::string typeX11(const std::string& text) {
    if (now() - a.mapAt < 80) return "later";
    if (std::ranges::all_of(text, [](unsigned char c) { return c < 0x80; })) {
        if (a.foreign) { a.foreign = false; a.mapAt = now(); keymap(a.keySeat.lock(), a.plain); return "later"; }
        auto map = xkb_state_get_keymap(a.us);
        for (char c : text) {
            auto want = c == '\n' ? XKB_KEY_Return : c == '\t' ? XKB_KEY_Tab : xkb_utf32_to_keysym(c);
            for (int n = 1; n < 89; ++n) for (int level : {0, 1}) {
                const xkb_keysym_t* syms;
                if (n >= KEY_KPASTERISK && n != KEY_SPACE) continue;
                if (xkb_keymap_key_get_syms_by_level(map, n + 8, 0, level, &syms) != 1 || *syms != want) continue;
                if (level) key(KEY_LEFTSHIFT, true);
                key(n, true); key(n, false);
                if (level) key(KEY_LEFTSHIFT, false);
                n = 89;
                break;
            }
        }
        return "ok";
    }
    if (a.staged != text) {
        a.sequence.clear();
        if (install(text, 0, a.sequence) < text.size()) return "refused unsupported";
        a.staged = text;
        a.foreign = true;
        a.mapAt = now();
        return "later";
    }
    for (int n : a.sequence) { key(n, true); key(n, false); }
    a.staged.clear();
    a.mapAt = now();
    return "ok";
}

static bool dragging() {
    auto& d = PROTO::data->m_dnd;
    return d.currentSource && a.grab && d.originSurface == a.grab;
}

static void restorePointer() {
    auto u = g_pSeatManager->m_state.pointerFocus.lock();
    if (auto target = seat(a.pointer.lock())) for (auto& r : target->m_pointers) if (r) {
        if (r->m_currentSurface == a.pointer && a.pointer != u) r->sendLeave();
        if (same(u, a.pointer.lock())) {
            r->sendEnter(u, g_pSeatManager->m_lastLocalCoords);
            r->sendMotion(now(), g_pSeatManager->m_lastLocalCoords);
        }
        r->sendFrame();
    }
}

static void motion() {
    if (dragging()) {
        auto& d = PROTO::data->m_dnd;
        d.mouseMove.reset();
        d.mouseButton.reset();
        d.touchPos = a.pos;
        if (g_pSeatManager->m_state.dndPointerFocus != a.pointer || !d.focusedDevice) {
            g_pSeatManager->m_state.dndPointerFocus = a.pointer;
            PROTO::data->updateDrag();
        }
        if (d.focusedDevice) d.focusedDevice->sendMotion(now(), a.local);
    } else if (auto target = seat(a.pointer.lock())) {
        for (auto& r : target->m_pointers) if (r) {
            if (r->m_currentSurface != a.pointer) r->sendLeave();
            r->sendEnter(a.pointer.lock(), a.local);
            r->sendMotion(now(), a.local);
            r->sendFrame();
        }
    }
}

// Nobody paints a window on a desktop that is not shown, so the agent would see its old picture after every click.
// While the agent works in one it is told that it is visible. True when it was asleep.
static bool wake(PHLWINDOW w) {
    if (!validMapped(w) || !w->m_workspace || w->m_workspace->visible()) return false;
    bool asleep = !a.awake.contains(w->metadata().stableID());
    a.awake[w->metadata().stableID()] = now() + 10000;
    if (asleep) wl_event_source_timer_update(a.painter, 1);
    return asleep;
}

static int paint(void*) {
    auto frame = [](Surface s) {
        if (s) s->breadthfirst([](Surface s, const Vector2D&, void*) { s->frame(Time::steadyNow()); }, nullptr);
    };
    for (auto& w : windowState()->windows()) {
        if (!validMapped(w)) continue;
        auto it = a.awake.find(w->metadata().stableID());
        if (it == a.awake.end()) continue;
        bool shown = w->m_workspace && w->m_workspace->visible(), over = now() > it->second;
        if (shown || over) { a.awake.erase(it); w->setSuspended(!shown); continue; }
        w->setSuspended(false);
        frame(w->wlSurface()->resource());
        if (!w->backend().isX11()) w->popupHead()->breadthfirst([](SP<CPopup> p, void* f) {
            if (p->wlSurface()) (*(decltype(frame)*)f)(p->wlSurface()->resource());
        }, (void*)&frame);
    }
    std::erase_if(a.awake, [](auto& e) { return now() > e.second; });
    if (!a.awake.empty()) wl_event_source_timer_update(a.painter, 16);
    return 0;
}

static std::string point(uint64_t id, Vector2D pos) {
    auto hit = viewState()->hitTest();
    auto mon = State::monitorState()->query().vec(pos).run();
    Vector2D local;
    PHLLS layer;
    PHLWINDOW w;
    Surface s;
    auto layers = [&](int top, int bottom, bool popup) {
        for (int i = top; mon && !s && i >= bottom; --i)
            for (auto& l : mon->m_layerSurfaceLayers[i] | std::views::reverse) {
                if (!validMapped(l) || !l->acceptsInput() || l->m_namespace == "flamewake") continue;
                if (popup) {
                    if (auto p = l->popupHead()->at(pos, true)) {
                        s = p->wlSurface()->resource();
                        local = pos - p->coordsGlobal();
                    }
                } else std::tie(s, local) = l->wlSurface()->resource()->at(pos - l->m_geometry.pos(), true);
                if (s) { layer = l.lock(); break; }
            }
    };
    if (id) {
        for (auto& win : windowState()->windows())
            if (validMapped(win) && win->metadata().stableID() == id) { w = win; break; }
    } else {
        layers(3, 0, true);
        layers(3, 2, false);
        if (!s) w = hit.windowAt(pos, ALLOW_FLOATING);
    }
    if (w) {
        if (!w->backend().isX11()) s = hit.windowSurfaceAt(pos, w, local);
        if (!s) {
            s = w->wlSurface()->resource();
            local = pos - w->position(IGeometric::GEOMETRIC_GOAL);
            if (w->backend().isX11()) local = w->backend().surfaceLocalToBuffer(local);
        }
    } else if (!id) layers(1, 0, false);
    if (!s) return "refused gone";
    if (busy(s)) return "refused busy";
    if (!seat(s)) return "refused unsupported";
    if (a.grab && !dragging() && s != a.grab) {
        local = a.local + pos - a.pos;
        s = a.grab.lock();
        w = a.pointed.lock();
        layer = a.layer.lock();
    }
    if (a.pointer != s && !dragging()) restorePointer();
    a.pos = pos;
    a.local = local;
    a.pointer = s;
    a.pointed = w;
    wake(w);
    a.layer = layer;
    motion();
    return "ok";
}

static void button(uint32_t c, bool down) {
    if (down) {
        if (a.pointed) focus(a.pointed->wlSurface()->resource(), a.pointed.lock());
        else if (a.layer && a.layer->m_keyboardInteractivity) focus(a.layer->wlSurface()->resource(), nullptr);
        a.grab = a.pointer;
        a.buttons.insert(c);
    } else a.buttons.erase(c);
    if (!down && dragging()) PROTO::data->dropDrag();
    else if (auto target = seat(a.pointer.lock())) {
        for (auto& k : target->m_keyboards) if (k) k->sendMods(mods(), 0, 0, 0);
        for (auto& r : target->m_pointers) if (r) {
            r->sendEnter(a.pointer.lock(), a.local);
            r->sendButton(now(), c, down ? WL_POINTER_BUTTON_STATE_PRESSED : WL_POINTER_BUTTON_STATE_RELEASED);
            r->sendFrame();
        }
    }
    if (a.buttons.empty()) a.grab.reset();
}

static void release() {
    while (!a.buttons.empty()) button(*a.buttons.begin(), false);
    while (!a.keys.empty()) key(*a.keys.begin(), false);
    restorePointer();
    leave();
}

static PHLLS userLayer() { return user() ? viewState()->query().type(VIEW_TYPE_LAYER_SURFACE).surface(user()).runLayer() : nullptr; }

static bool locked() {
    auto layer = userLayer();
    return g_pSessionLockManager->isSessionLocked() || (layer && layer->m_keyboardInteractivity == 1 && layer != a.menu);
}

static void lockChanged() {
    bool state = locked();
    if (a.locked == state) return;
    a.locked = state;
    if (state) release();
    event(state ? "locked,1" : "locked,0");
    // A microphone that was kept on by two presses must not stay on behind the lock.
    if (state && a.talking) event("talk,0");
    if (state) a.latched = a.talking = false;
}

static void talk(bool on) {
    if (on != a.talking) event(on ? "talk,1" : "talk,0");
    a.talking = on;
}

static void userKey(IKeyboard::SKeyEvent e, Event::SCallbackInfo&) {
    auto t = now();
    auto c = e.keycode;
    if (same(user(), a.keyboard.lock())) {
        while (!a.keys.empty()) key(*a.keys.begin(), false);
        leave();
    }
    if (e.state == WL_KEYBOARD_KEY_STATE_PRESSED) {
        a.lastKey = t;
        a.opening = 0;
        a.userKeys.insert(c);
        if (c == KEY_ESC) {
            if (t - a.escape < 400) {
                release();
                event("stop");
                a.escape = 0;
            } else a.escape = t;
        }
        a.alone = c == a.talkKey && a.userKeys.size() == 1;
        if (a.alone) wl_event_source_timer_update(a.hold, 151);
        else {
            a.tap = 0;
            if (!a.latched) talk(false);
        }
    } else {
        a.userKeys.erase(c);
        if (c != a.talkKey || !a.alone) return;
        a.alone = false;
        wl_event_source_timer_update(a.hold, 0);
        if (a.locked) return;
        if (t - a.lastKey > 150) {
            if (!a.latched) talk(false);
            a.tap = 0;
        } else if (a.latched || t - a.tap < 400) {
            a.latched = !a.latched;
            talk(a.latched);
            a.tap = 0;
        } else a.tap = t;
    }
}

static void userPointer() {
    auto p = g_pSeatManager->m_state.pointerFocus.lock();
    if (same(p, a.pointer.lock())) {
        while (!a.buttons.empty()) button(*a.buttons.begin(), false);
        restorePointer();
    }
}

static void opening(PHLWINDOW w) {
    auto pid = w->backend().pid();
    if (now() >= a.opening && !a.owners.contains(pid)) return;
    a.opening = 0;
    if (std::ranges::none_of(windowState()->windows(), [&](const auto& other) {
        return other != w && validMapped(other) && other->backend().pid() == pid && !a.mine.contains(other->metadata().stableID());
    })) a.owners.insert(pid);
    a.mine.insert(w->metadata().stableID());
    w->windowTarget()->setFloatingInitial(true);
    w->m_state |= WINDOW_STATE_NO_INITIAL_FOCUS;
    w->m_ruleApplicator->renderUnfocusedOverride(Types::COverridableVar(true, Types::PRIORITY_SET_PROP));
}

// Where it covers the active window of the user least.
static void stand(PHLWINDOW w) {
    auto m = w->m_monitor.lock();
    auto active = focusState()->window();
    auto box = active ? active->getWindowMainSurfaceBox() : CBox{};
    // The part without panels.
    auto free = m->logicalBoxMinusReserved();
    auto size = Vector2D{free.w * .6, free.h * .7}.round();
    if (auto min = w->minSize(); min && min == w->maxSize()) size = *min;
    auto gap = free.size() - size;
    CBox best;
    double least = INFINITY;
    for (auto offset : {Vector2D{}, Vector2D{gap.x, 0.0}, Vector2D{0.0, gap.y}, gap, gap / 2}) {
        CBox candidate{free.pos() + offset, size};
        auto overlap = candidate.intersection(box);
        double area = overlap.w * overlap.h;
        if (area < least) { least = area; best = candidate; }
    }
    w->windowTarget()->setPositionGlobal(best);
}

// The user is at another desktop than this window. It comes to them, their focus stays where it is.
static void bring(PHLWINDOW w) {
    auto m = focusState()->monitor();
    if (!m) m = w->m_monitor.lock();
    if (!w->isFloating()) g_layoutManager->changeFloatingMode(w->windowTarget());
    globalWindowController()->moveWindowToWorkspace(w, m->m_activeWorkspace);
    stand(w);
}

static void place(PHLWINDOW w) {
    if (!a.mine.contains(w->metadata().stableID())) return;
    stand(w);
    // As for a person, what a shortcut or a menu has opened gets the keyboard.
    if (now() < a.awaiting || !a.keyboard || (a.menu && !a.focused)) {
        a.awaiting = 0;
        focus(w->wlSurface()->resource(), w);
    }
}

static std::string windows() {
    std::string out = "[";
    for (auto& w : windowState()->windows() | std::views::reverse) if (validMapped(w)) {
        auto b = w->getWindowMainSurfaceBox();
        auto& meta = w->metadata();
        if (out.size() > 1) out += ",";
        out += std::format(R"({{"id":{},"app":"{}","title":"{}","x":{},"y":{},"w":{},"h":{},"visible":{},"mine":{},"user":{},"agent":{}}})",
            meta.stableID(), escapeJSONStrings(meta.appID()), escapeJSONStrings(meta.title()), b.x, b.y, b.w, b.h,
            w->m_workspace && w->m_workspace->visible(), a.mine.contains(meta.stableID()), w == focusState()->window(), w == a.focused);
    }
    return out + "]";
}

static bool chord(unsigned mask, uint32_t code) {
    using namespace Keybinds;
    SResolvedKey trigger{.sym = xkb_state_key_get_one_sym(a.us, code + 8), .code = code + 8};
    if (code == KEY_LEFTMETA || code == KEY_RIGHTMETA) trigger.modifier = Input::eKeyboardModifiers(64);
    SBindEventContext ctx{.heldKeys = {&trigger, 1}, .trigger = trigger, .modifiersNow = Input::ModifierMask(mask),
        .modifiersAtPress = Input::ModifierMask(mask), .device = g_pSeatManager->m_keyboard.lock(), .submap = std::string(mgr()->currentSubmap())};
    bool found = false;
    // The keys that follow are for what this opens, not for the window before it.
    leave();
    a.awaiting = now() + 3000;
    for (bool pressed : {true, false}) {
        ctx.pressed = pressed;
        for (auto bind : mgr()->registry().binds()) if (bind->matches(ctx) == BIND_MATCH_FULL) {
            a.opening = now() + 3000;
            mgr()->invokeBind(bind, pressed);
            found = true;
            break;
        }
    }
    return found;
}

static IPC::Socket1::SResponse request(const IPC::Socket1::SRequest& rq) {
    std::istringstream in(rq.command);
    std::string name, op;
    in >> name >> op;
    a.lastRequest = now();
    wl_event_source_timer_update(a.timeout, 10000);
    if (op == "hello") return "flamewake 4";
    if (op == "windows") return windows();
    if (op == "talkkey") { in >> a.talkKey; return "ok"; }
    if (locked()) return "refused locked";
    if (op == "release") { release(); return "ok"; }
    uint64_t id;
    uint32_t c;
    int value;
    Vector2D v;
    if (op == "chord") {
        in >> value >> c;
        return chord(value, c) ? "ok" : "refused unsupported";
    }
    if (op == "wake") {
        in >> id;
        for (auto& w : windowState()->windows()) if (validMapped(w) && w->metadata().stableID() == id) return wake(w) ? "asleep" : "ok";
        return "refused gone";
    }
    if (op == "bring") {
        in >> id;
        for (auto& w : windowState()->windows()) if (validMapped(w) && w->metadata().stableID() == id) {
            if (!w->m_workspace || w->m_workspace->visible()) return "ok";
            bring(w);
            return "refused moved";
        }
        return "refused gone";
    }
    if (op == "point") {
        in >> id >> v.x >> v.y;
        return point(id, v);
    }
    bool keyboard = op == "key" || op == "text" || op == "follow";
    Surface s = op == "follow" ? user() : keyboard ? a.keyboard.lock() : a.pointer.lock();
    if (!s || !s->m_mapped) return "refused gone";
    if (busy(s)) return "refused busy";
    auto target = seat(s);
    if (!target) return "refused unsupported";
    if (keyboard) {
        auto w = op == "follow" ? viewState()->query().surface(s).runWindow() : a.focused.lock();
        focus(s, w);
        wake(w);
        if (op == "key") {
            if (a.foreign) {
                if (now() - a.mapAt < 80) return "later";
                a.foreign = false;
                a.mapAt = now();
                keymap(target, a.plain);
                return "later";
            }
            if (w && w->backend().isX11() && now() - a.mapAt < 80) return "later";
            in >> c >> value;
            if (value) a.opening = now() + 3000;
            key(c, value);
        } else if (op == "text") {
            std::string b64;
            in >> b64;
            gsize size;
            auto bytes = g_base64_decode(b64.c_str(), &size);
            std::string text((char*)bytes, size);
            g_free(bytes);
            a.opening = now() + 3000;
            if (w && w->backend().isX11()) return typeX11(text);
            typeText(text);
        }
    } else if (op == "nudge") {
        in >> v.x >> v.y;
        for (auto& r : PROTO::relativePointer->m_relativePointers)
            if (r->client() == s->client()) r->sendRelativeMotion(now() * 1000, v, v);
        auto surf = CWLSurface::fromResource(s);
        auto constraint = surf ? surf->constraint() : nullptr;
        if (!constraint || !constraint->isActive() || !constraint->isLocked()) {
            a.pos += v;
            a.local += v;
            motion();
        }
    } else if (op == "button") {
        in >> c >> value;
        if (value) a.opening = now() + 3000;
        button(c, value);
    } else if (op == "wheel") {
        in >> v.x >> v.y;
        for (auto& r : target->m_pointers) if (r) {
            r->sendEnter(s, a.local);
            r->sendAxisSource(WL_POINTER_AXIS_SOURCE_WHEEL);
            for (auto axis : {WL_POINTER_AXIS_HORIZONTAL_SCROLL, WL_POINTER_AXIS_VERTICAL_SCROLL}) {
                double n = axis == WL_POINTER_AXIS_HORIZONTAL_SCROLL ? v.x : v.y;
                if (!n) continue;
                r->sendAxisValue120(axis, n * 120);
                r->sendAxisDiscrete(axis, n);
                r->sendAxis(now(), axis, n * 15);
            }
            r->sendFrame();
        }
    } else return "refused unsupported";
    return "ok";
}

APICALL EXPORT std::string PLUGIN_API_VERSION() { return HYPRLAND_API_VERSION; }

// The agent must not see its own fire, everybody else who takes a picture of the screen must.
static CFunctionHook* layerHook = nullptr;
static void layerWithoutFire(Render::IHyprRenderer* self, Render::CRenderContext& ctx, PHLLS layer, PHLMONITOR monitor,
                             const Time::steady_tp& time, bool popups, bool lockscreen, bool workspaceScene) {
    if (layer && layer->m_namespace == "flamewake" && !ctx.shouldRenderContent(true)) return;
    ((decltype(&layerWithoutFire))layerHook->m_original)(self, ctx, layer, monitor, time, popups, lockscreen, workspaceScene);
}

APICALL EXPORT PLUGIN_DESCRIPTION_INFO PLUGIN_INIT(HANDLE h) {
    if (std::string_view(__hyprland_api_get_hash()) != __hyprland_api_get_client_hash()) {
        const char* message = "Flamewake: Hyprland version mismatch, rebuild the plugin";
        HyprlandAPI::addNotification(h, message, CHyprColor(1.F, .2F, .2F, 1.F), 6000);
        throw std::runtime_error(message);
    }
    for (auto& f : HyprlandAPI::findFunctionsByName(h, "renderLayer"))
        if (f.demangled.contains("IHyprRenderer::renderLayer(")) layerHook = HyprlandAPI::createFunctionHook(h, f.address, (void*)&layerWithoutFire);
    if (!layerHook || !layerHook->hook()) throw std::runtime_error("Flamewake: cannot hide the fire from the agent");
    auto ctx = xkb_context_new(XKB_CONTEXT_NO_FLAGS);
    xkb_rule_names rules{"evdev", "pc105", "us", "", ""};
    auto map = xkb_keymap_new_from_names(ctx, &rules, XKB_KEYMAP_COMPILE_NO_FLAGS);
    a.us = xkb_state_new(map);
    auto plain = xkb_keymap_get_as_string(map, XKB_KEYMAP_FORMAT_TEXT_V1);
    a.plain = plain;
    free(plain);
    xkb_keymap_unref(map);
    xkb_context_unref(ctx);
    a.hold = wl_event_loop_add_timer(g_pCompositor->m_wlEventLoop, [](void*) {
        if (a.alone && !a.latched && !a.locked) talk(true);
        return 0;
    }, nullptr);
    a.timeout = wl_event_loop_add_timer(g_pCompositor->m_wlEventLoop, [](void*) {
        if (!a.keys.empty() || !a.buttons.empty()) release();
        return 0;
    }, nullptr);
    a.painter = wl_event_loop_add_timer(g_pCompositor->m_wlEventLoop, paint, nullptr);
    auto& events = Event::bus()->m_events;
    a.draw = events.render.stage.listen([](Event::SRenderStageEvent e) {
        if (e.stage != RENDER_POST_WINDOWS || !e.context || e.context->get().readOnlyEffects()) return;
        auto popup = [&](PHLWINDOW w) {
            if (!validMapped(w) || w->isFloating() || w == focusState()->window() || w->backend().isX11() ||
                !w->popupHead()->allMappedChildrenCount() || !g_pHyprRenderer->shouldRenderWindow(w, e.monitor)) return;
            g_pHyprRenderer->renderWindow(e.context->get(), w, e.monitor, w->presentation().renderPresentation(),
                                          Time::steadyNow(), true, Render::RENDER_PASS_POPUP);
        };
        popup(a.focused.lock());
        if (a.pointed != a.focused) popup(a.pointed.lock());
    });
    a.early = events.window.openEarly.listen(opening);
    a.open = events.window.open.listen(place);
    a.key = events.input.keyboard.key.listen(userKey);
    a.move = events.input.mouse.move.listen([](Vector2D, Event::SCallbackInfo&) { userPointer(); });
    a.button = events.input.mouse.button.listen([](IPointer::SButtonEvent e, Event::SCallbackInfo&) {
        userPointer();
        if (e.state == WL_POINTER_BUTTON_STATE_PRESSED) {
            a.opening = 0;
            a.userGrab = g_pSeatManager->m_state.pointerFocus;
            a.userButtons.insert(e.button);
        } else {
            a.userButtons.erase(e.button);
            if (a.userButtons.empty()) a.userGrab.reset();
        }
    });
    a.focus = g_pSeatManager->m_events.keyboardFocusChange.listen([] {
        if (auto layer = userLayer(); layer && now() < a.awaiting) {
            // A menu that the agent's shortcut has opened. It took the keyboard of the user, the agent types there too.
            a.awaiting = 0;
            a.menu = layer;
            lockChanged();
            a.keyboard = user();
            return;
        }
        lockChanged();
        if (same(user(), a.keyboard.lock())) { a.keys.clear(); leave(); }
        else if (a.keySeat && a.keyboard) {
            wl_array held{};
            for (auto& r : a.keySeat->m_keyboards) if (r) {
                r->sendEnter(a.keyboard.lock(), &held);
                r->sendMods(mods(), 0, 0, 0);
            }
        }
    });
    a.lock = g_pSessionLockManager->m_events.lock.listen(lockChanged);
    a.unlock = g_pSessionLockManager->m_events.unlock.listen(lockChanged);
    a.command = HyprlandAPI::registerHyprCtlCommand(h, {.name = "flamewake", .match = IPC::Socket1::COMMAND_MATCH_PREFIX, .handler = request});
    return {"flamewake", "Independent desktop input", "Flamewake", "1"};
}

APICALL EXPORT void PLUGIN_EXIT() {
    release();
    wl_event_source_remove(a.hold);
    wl_event_source_remove(a.timeout);
    wl_event_source_remove(a.painter);
    xkb_state_unref(a.us);
}
