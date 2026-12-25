"""One step on the app's window through Win32: prints one line of JSON."""
import ctypes, ctypes.wintypes as w, json, sys, time
u = ctypes.windll.user32
ctypes.windll.shcore.SetProcessDpiAwareness(2)
pid, what, args = int(sys.argv[1]), sys.argv[2], sys.argv[3:]
Proc = ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)

def windows():
    found = []
    def each(h, _):
        if u.IsWindowVisible(h):
            t = ctypes.create_unicode_buffer(200); u.GetWindowTextW(h, t, 200)
            c = ctypes.create_unicode_buffer(200); u.GetClassNameW(h, c, 200)
            p = w.DWORD(); u.GetWindowThreadProcessId(h, ctypes.byref(p))
            found.append((h, p.value, t.value, c.value))
        return True
    u.EnumWindows(Proc(each), 0)
    return found

def main():
    for h, p, t, c in windows():
        if p == pid and t == "AI CAD Workbench":
            return h
    return None

class PLACEMENT(ctypes.Structure):
    _fields_ = [("length", w.UINT), ("flags", w.UINT), ("show", w.UINT), ("min", w.POINT), ("max", w.POINT), ("normal", w.RECT)]

def rect(r):
    return [r.left, r.top, r.right, r.bottom]

h = main()
if what == "state":
    if not h:
        print(json.dumps(None)); sys.exit()
    r = w.RECT(); u.GetWindowRect(h, ctypes.byref(r))
    c = w.RECT(); u.GetClientRect(h, ctypes.byref(c))
    pl = PLACEMENT(); pl.length = ctypes.sizeof(pl); u.GetWindowPlacement(h, ctypes.byref(pl))
    print(json.dumps({"rect": rect(r), "client": [c.right, c.bottom], "zoomed": bool(u.IsZoomed(h)), "iconic": bool(u.IsIconic(h)), "normal": rect(pl.normal), "dpi": u.GetDpiForWindow(h), "front": u.GetForegroundWindow() == h, "screen": [u.GetSystemMetrics(0), u.GetSystemMetrics(1)]}))
elif what == "windows":
    print(json.dumps([[p == pid, t, c] for _, p, t, c in windows()]))
elif what == "move":
    x, y, ww, hh = map(int, args); print(u.SetWindowPos(h, 0, x, y, ww, hh, 0x0004))
elif what == "show":
    print(u.ShowWindow(h, {"max": 3, "min": 6, "restore": 9}[args[0]]))
elif what == "close":
    print(u.PostMessageW(h, 0x0010, 0, 0))
elif what == "click":
    x, y, right = int(args[0]), int(args[1]), args[2] == "right"
    u.SetForegroundWindow(h); u.SetCursorPos(x, y); time.sleep(0.1)
    u.mouse_event(0x0008 if right else 0x0002, 0, 0, 0, 0); u.mouse_event(0x0010 if right else 0x0004, 0, 0, 0, 0); print(1)
elif what == "keys":
    # e.g. ctrl shift 0x52
    codes = [{"ctrl": 0x11, "shift": 0x10, "alt": 0x12}.get(a) or int(a, 16) for a in args]
    for c in codes: u.keybd_event(c, u.MapVirtualKeyW(c, 0), 0, 0); time.sleep(0.03)
    for c in reversed(codes): u.keybd_event(c, u.MapVirtualKeyW(c, 0), 2, 0); time.sleep(0.03)
    print(1)
