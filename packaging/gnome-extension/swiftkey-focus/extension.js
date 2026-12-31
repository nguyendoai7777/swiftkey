import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import { Extension } from 'resource:///org/gnome/shell/extensions/extension.js';
import * as IBusManager from 'resource:///org/gnome/shell/misc/ibusManager.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as Keyboard from 'resource:///org/gnome/shell/ui/status/keyboard.js';

/** Số ký tự tối đa lấy bên trái con trỏ: đủ cho từ dài nhất. */
const CARET_WORD_MAX = 32;
/** Chờ app báo xong một đợt đổi con trỏ rồi mới đọc (VS Code báo hai lần liền nhau). */
const CARET_SETTLE_MS = 25;

const BRIDGE_IFACE = `
<node>
  <interface name="com.sandtechs.SwiftkeyBridge">
    <method name="GetState">
      <arg type="s" direction="out" name="appId"/>
      <arg type="s" direction="out" name="wmClass"/>
      <arg type="s" direction="out" name="title"/>
      <arg type="b" direction="out" name="isOverview"/>
    </method>
    <method name="GetStateV2">
      <arg type="s" direction="out" name="appId"/>
      <arg type="s" direction="out" name="wmClass"/>
      <arg type="s" direction="out" name="title"/>
      <arg type="b" direction="out" name="isOverview"/>
      <arg type="u" direction="out" name="pid"/>
      <arg type="b" direction="out" name="isWayland"/>
      <arg type="b" direction="out" name="hasTextFocus"/>
      <arg type="b" direction="out" name="isPassword"/>
      <arg type="b" direction="out" name="isFullscreen"/>
    </method>
    <method name="GetLayout">
      <arg type="s" direction="out" name="kind"/>
      <arg type="s" direction="out" name="id"/>
    </method>
    <method name="GetUrlField">
      <arg type="b" direction="out" name="isUrlField"/>
    </method>
    <method name="ListWindows">
      <arg type="a(ssss)" direction="out" name="windows"/>
    </method>
  </interface>
</node>`;

export default class SwiftkeyFocusExtension extends Extension {
    enable() {
        this._signals = [];
        this._ibusSignals = [];
        this._trackedWin = null;
        this._trackedWinSig = 0;
        this._x11TextFocus = false;
        this._lastKey = '';
        this._lastUrlField = null;
        this._caretTimer = 0;

        this._dbusImpl = Gio.DBusExportedObject.wrapJSObject(BRIDGE_IFACE, this);
        this._dbusImpl.export(Gio.DBus.session, '/com/sandtechs/SwiftkeyBridge');
        this._ownerId = Gio.bus_own_name_on_connection(
            Gio.DBus.session,
            'com.sandtechs.SwiftkeyBridge',
            Gio.BusNameOwnerFlags.REPLACE,
            null,
            null,
        );

        const push = () => this._pushFocus();
        this._signals.push([
            global.display,
            global.display.connect('notify::focus-window', () => {
                this._x11TextFocus = false;
                this._watchFocusedWindow(global.display.focus_window);
                this._pushFocus();
            }),
        ]);
        this._signals.push([Main.overview, Main.overview.connect('showing', push)]);
        this._signals.push([Main.overview, Main.overview.connect('hidden', push)]);

        const im = Main.inputMethod;
        if (im) {
            this._origImUpdate = im.update;
            this._origImReset = im._fullReset;
            im.update = (...args) => {
                const ret = this._origImUpdate.apply(im, args);
                this._pushFocus();
                return ret;
            };
            im._fullReset = (...args) => {
                const ret = this._origImReset.apply(im, args);
                this._pushFocus();
                return ret;
            };
            this._signals.push([im, im.connect('notify::content-purpose', push)]);
            this._signals.push([im, im.connect('notify::content-hints', push)]);
            this._signals.push([im, im.connect('cursor-location-changed', push)]);
            // GNOME cũ không có tín hiệu này: khi đó chỉ còn cách theo phím mũi tên trong daemon.
            if (GObject.signal_lookup('surrounding-text-set', im.constructor.$gtype)) {
                this._signals.push([
                    im,
                    im.connect('surrounding-text-set', () => this._scheduleCaret()),
                ]);
            }
        }

        const ibusMgr = IBusManager.getIBusManager();
        if (ibusMgr) {
            this._ibusSignals.push([
                ibusMgr,
                ibusMgr.connect('focus-in', () => {
                    this._x11TextFocus = true;
                    this._pushFocus();
                }),
            ]);
            this._ibusSignals.push([
                ibusMgr,
                ibusMgr.connect('focus-out', () => {
                    this._x11TextFocus = false;
                    this._pushFocus();
                }),
            ]);
        }

        const sources = Keyboard.getInputSourceManager();
        this._signals.push([
            sources,
            sources.connect('current-source-changed', () => this._pushLayout()),
        ]);

        this._watchFocusedWindow(global.display.focus_window);
        this._pushFocus();
        this._pushLayout();
    }

    disable() {
        if (this._caretTimer) {
            GLib.source_remove(this._caretTimer);
            this._caretTimer = 0;
        }
        this._watchFocusedWindow(null);
        const im = Main.inputMethod;
        if (im) {
            if (this._origImUpdate) {
                im.update = this._origImUpdate;
                this._origImUpdate = null;
            }
            if (this._origImReset) {
                im._fullReset = this._origImReset;
                this._origImReset = null;
            }
        }
        for (const [obj, id] of this._signals) {
            obj.disconnect(id);
        }
        this._signals = [];
        for (const [obj, id] of this._ibusSignals) {
            obj.disconnect(id);
        }
        this._ibusSignals = [];

        if (this._ownerId) {
            Gio.bus_unown_name(this._ownerId);
            this._ownerId = 0;
        }
        if (this._dbusImpl) {
            this._dbusImpl.unexport();
            this._dbusImpl = null;
        }
    }

    _watchFocusedWindow(win) {
        if (this._trackedWin && this._trackedWinSig) {
            this._trackedWin.disconnect(this._trackedWinSig);
        }
        this._trackedWin = win || null;
        this._trackedWinSig = this._trackedWin
            ? this._trackedWin.connect('notify::fullscreen', () => this._pushFocus())
            : 0;
    }

    _readFocusV2() {
        const isOverview = Boolean(Main.overview.visibleTarget || Main.overview.visible);
        const win = global.display.focus_window;
        if (!win) {
            return ['', '', '', isOverview, 0, false, false, false, false];
        }
        const tracker = Shell.WindowTracker.get_default();
        const app = tracker.get_window_app(win);
        const appId = app ? (app.get_id() || '') : '';
        const wmClass = win.get_wm_class() || '';
        const title = win.get_title() || '';
        const pid = Math.max(0, win.get_pid() | 0) >>> 0;
        const isWayland = win.get_client_type() === Meta.WindowClientType.WAYLAND;
        const isFullscreen = Boolean(win.is_fullscreen());

        const im = Main.inputMethod;
        const waylandImFocus = Boolean(im && im.currentFocus !== null);
        const hasTextFocus = isWayland
            ? waylandImFocus
            : Boolean(waylandImFocus || this._x11TextFocus);

        const isPassword = this._isPasswordField();

        return [
            appId,
            wmClass,
            title,
            isOverview,
            pid,
            isWayland,
            hasTextFocus,
            isPassword,
            isFullscreen,
        ];
    }

    _pushFocus() {
        this._pushUrlField();
        const state = this._readFocusV2();
        const key = JSON.stringify(state);
        if (key === this._lastKey) {
            return;
        }
        this._lastKey = key;
        this._notify('NotifyFocusV2', new GLib.Variant('(sssbubbbb)', state));
    }

    _isPasswordField() {
        const im = Main.inputMethod;
        const purpose = im ? im.contentPurpose : 0;
        const hints = im ? im.contentHints : 0;
        return Boolean(
            purpose === Clutter.InputContentPurpose.PASSWORD ||
                purpose === Clutter.InputContentPurpose.PIN ||
                (hints & Clutter.InputContentHintFlags.HIDDEN_TEXT) !== 0,
        );
    }

    _scheduleCaret() {
        if (this._caretTimer) {
            GLib.source_remove(this._caretTimer);
        }
        this._caretTimer = GLib.timeout_add(GLib.PRIORITY_DEFAULT, CARET_SETTLE_MS, () => {
            this._caretTimer = 0;
            this._notify('NotifyCaret', new GLib.Variant('(ss)', this._readCaret()));
            return GLib.SOURCE_REMOVE;
        });
    }

    /** Chỉ phần chữ liền sát bên trái con trỏ và một ký tự bên phải, không lấy cả đoạn văn. */
    _readCaret() {
        const im = Main.inputMethod;
        const [text, cursor, anchor] = im.getSurroundingText();
        if (!text || cursor !== anchor || im.currentFocus === null || this._isPasswordField()) {
            return ['', ''];
        }
        const chars = Array.from(text);
        const before = chars.slice(Math.max(0, cursor - CARET_WORD_MAX), cursor).join('');
        return [before.match(/\S*$/u)[0], chars[cursor] ?? ''];
    }

    _pushUrlField() {
        const isUrlField = this.GetUrlField();
        if (isUrlField !== this._lastUrlField) {
            this._lastUrlField = isUrlField;
            this._notify('NotifyUrlField', new GLib.Variant('(b)', [isUrlField]));
        }
    }

    _pushLayout() {
        this._notify('NotifyLayout', new GLib.Variant('(ss)', this.GetLayout()));
    }

    _notify(method, args) {
        Gio.DBus.session.call(
            'com.sandtechs.Swiftkey',
            '/com/sandtechs/SwiftkeyFocus',
            'com.sandtechs.SwiftkeyFocus',
            method,
            args,
            null,
            Gio.DBusCallFlags.NO_AUTO_START,
            500,
            null,
            null,
        );
    }

    GetState() {
        const [appId, wmClass, title, isOverview] = this._readFocusV2();
        return [appId, wmClass, title, isOverview];
    }

    GetStateV2() {
        return this._readFocusV2();
    }

    GetLayout() {
        const source = Keyboard.getInputSourceManager().currentSource;
        return source ? [source.type, source.id] : ['', ''];
    }

    /** Con trỏ đang ở ô kiểu URL (thanh địa chỉ của Chrome). */
    GetUrlField() {
        const im = Main.inputMethod;
        return Boolean(
            im && im.currentFocus !== null && im.contentPurpose === Clutter.InputContentPurpose.URL,
        );
    }

    ListWindows() {
        const tracker = Shell.WindowTracker.get_default();
        const out = [];
        for (const actor of global.get_window_actors()) {
            const win = actor.get_meta_window();
            if (!win || win.is_skip_taskbar()) {
                continue;
            }
            const app = tracker.get_window_app(win);
            const appId = app ? (app.get_id() || '') : '';
            const name = app ? (app.get_name() || '') : '';
            const wmClass = win.get_wm_class() || '';
            const title = win.get_title() || '';
            if (appId || wmClass) {
                out.push([appId, name, wmClass, title]);
            }
        }
        return out;
    }
}
