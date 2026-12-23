"""Loads the built plugin in the stand-in game, with a stand-in Home Assistant and a settings folder of its own.
No real lamp, no window that takes the focus, nothing of the real settings.

python standin.py [page] [both] [guarded] [<ms>]...
    page      the settings page as the game serves it, twice in a row
    both      two loaders, a change of hands, five quick reloads
    guarded   the end of a game that ViceLights.exe watches
    <ms>      the end of a game whose process is gone so many ms after its window: when lamps and programs are back

Before: cargo build --release -p vice-lights-plugin --lib   and   cargo build -p vice-lights-plugin --example host
CARGO_TARGET_DIR counts if it is set. One at a time: the runs share the ports.
"""
import glob, http.server, json, os, re, shutil, socket, subprocess, sys, threading, time, urllib.error, urllib.request

TOOLS = os.path.dirname(os.path.abspath(__file__))
T = os.environ.get('CARGO_TARGET_DIR') or os.path.join(os.path.dirname(TOOLS), 'target')
HERE = os.path.join(T, 'standin')
newest = lambda pattern: max(glob.glob(pattern, recursive=True), key=os.path.getmtime)
CALLS, DELAY = [], 0.03


class HA(http.server.BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'

    def log_message(self, *a):
        pass

    def answer(self):
        came = time.time()
        body = self.rfile.read(int(self.headers.get('Content-Length') or 0))
        time.sleep(DELAY)
        out = b'[]'
        if self.path == '/api/states':
            out = json.dumps([{'entity_id': f'light.{n}', 'state': 'on', 'attributes': {'friendly_name': n, 'supported_color_modes': ['rgb']}} for n in 'abcd']).encode()
        elif self.path.startswith('/api/states/'):
            out = b'{"state": "on"}'
        elif self.path.startswith('/api/services/'):
            CALLS.append((came, self.path[14:], json.loads(body)))
        try:
            self.send_response(200)
            self.send_header('Content-Length', str(len(out)))
            self.end_headers()
            self.wfile.write(out)
        except OSError:
            pass
    do_GET = do_POST = answer


def home(name, **more):
    folder = os.path.join(HERE, 'homes', f'{name}-{int(time.time() * 1000)}')
    os.makedirs(folder)
    places = dict(zip(['sky', 'left', 'right', 'floor'], [['light.a'], ['light.b'], ['light.c'], ['light.d']]))
    data = {'language': 'en', 'room_source': 'ha', 'ha': {'url': f'http://127.0.0.1:{ha.server_port}', 'token': 'test'},
            'lights': ['light.a', 'light.b', 'light.c', 'light.d'], 'roles': places,
            'devices': {'icue': False, 'openrgb': False, 'dualsense': False, 'chroma': False}, **more}
    json.dump(data, open(os.path.join(folder, 'config.json'), 'w'))
    return folder


def start(folder, *mode):
    env = {**os.environ, 'VICE_LIGHTS_HOME': folder, 'VICE_LIGHTS_NO_PC_LIGHTS': '1'}
    p = subprocess.Popen([HOST, PLUGIN, *mode], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding='utf-8', creationflags=0x08000000)
    p.lines = []
    threading.Thread(target=lambda: p.lines.extend(iter(p.stdout.readline, '')), daemon=True).start()
    return p


def until(what, seconds=10):
    end = time.time() + seconds
    while time.time() < end:
        r = what()
        if r:
            return r
        time.sleep(0.02)
    raise SystemExit(f'waited in vain: {what}')


def said(p, text):
    return next((m for m in (re.search(text, line) for line in list(p.lines)) if m), None)


def open_port(port):
    with socket.socket() as s:
        s.settimeout(0.3)
        return s.connect_ex(('127.0.0.1', port)) == 0


def ask(base, path, key='', body=None, host=None):
    r = urllib.request.Request(base + path, data=None if body is None else json.dumps(body).encode(), headers={'X-Vice-Lights-Key': key, **({'Host': host} if host else {})})
    try:
        with urllib.request.urlopen(r, timeout=10) as a:
            return a.status, a.read().decode()
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode()


def page():
    for turn in (1, 2):
        folder = home('page')
        p = start(folder, '--page')
        port = int(until(lambda: said(p, r'the settings are at 127\.0\.0\.1:(\d+)'))[1])
        base = f'http://127.0.0.1:{port}'
        html = ask(base, '/')[1]
        key = re.search(r'"([0-9a-f]{48})"', html)[1]
        state = lambda: json.loads(ask(base, '/api/state', key)[1])
        until(lambda: state()['status']['alive'])
        print(f'turn {turn}: port {port}, in_game {state()["in_game"]}, effect {state()["status"]["effect"]}, runners {state()["runners"]}')
        print('  wrong key', ask(base, '/api/config', 'x', {})[0], ' other host', ask(base, '/api/config', key, {}, 'evil.example')[0], ' install', ask(base, '/api/install', key, {'folder': 'c:\\windows'}))
        t = time.time()
        ask(base, '/api/config', key, {'effects': {'calm': True, 'police_seconds': 1.5}, 'exe': 'c:\\evil.exe'})
        saved = json.load(open(os.path.join(folder, 'config.json')))
        print(f'  saved after {(time.time() - t) * 1000:.0f} ms: calm {saved["effects"]["calm"]}, police_seconds {saved["effects"]["police_seconds"]}, exe {saved["exe"]!r}, port {saved["port"]}')
        for name, body, end in [('tour', {'on': True}, {'on': False}), ('test', {'effect': 'hit'}, {'effect': ''}), ('device', {'id': 'x'}, {'id': ''}), ('dark', {'on': True}, {'on': False})]:
            code, answer = ask(base, '/api/' + name, key, body)
            answer = json.loads(answer)
            during = {k: answer['status'][k] for k in ('effect', 'test', 'device', 'dark')}
            ask(base, '/api/' + name, key, end)
            t = time.time()
            until(lambda: state()['status']['effect'].startswith('police') and not state()['tour'])
            print(f'  {name}: {code}, tour {answer["tour"]}, {during}, the game is back after {(time.time() - t) * 1000:.0f} ms')
        ask(base, '/api/tour', key, {'on': True})
        idle = socket.create_connection(('127.0.0.1', port))  # as a browser holds one
        t = time.time()
        if turn == 1:
            time.sleep(17.5)  # the page is "closed": its test must end by itself
            print(f'  page away for {time.time() - t:.1f} s: tour {state()["tour"]}, effect {state()["status"]["effect"]}')
        t = time.time()
        p.stdin.close()
        p.wait(20)
        print(f'  ended {p.returncode}, {[line.strip() for line in p.lines if "unloaded" in line]}, port open {open_port(port)}')


def both():
    """Two loaders, a change of hands, five quick reloads in one process."""
    p = start(home('both'))
    seen, t = {}, time.time()
    while p.poll() is None:
        ports = tuple(x for x in range(47823, 47833) if open_port(x))
        seen[ports] = seen.get(ports, 0) + 1
        time.sleep(0.05)
    print('ended', p.returncode, 'pages open at the same time:', seen)
    print('  ', [line.strip() for line in p.lines if 'unloaded' in line or 'settings are' in line or 'alive' in line])
    print('   slowest ticks', [line.split()[-1] for line in p.lines if 'slowest' in line])


def end(left, exe=''):
    folder = home('end', exe=exe)
    mark = os.path.join(folder, 'closed-program.exe')
    shutil.copy(MARK, mark)
    json.dump([{'tool': 'swarm', 'exe': mark, 'args': 'as before'}], open(os.path.join(folder, 'closed.json'), 'w'))
    CALLS.clear()
    p = start(folder, '--end', str(left))
    p.wait(40)
    closed, gone = (float(until(lambda w=w: said(p, w + r' at ([\d.]+)'))[1]) for w in ('closed', 'gone'))
    time.sleep(1.5)
    back = [(round((at - closed) * 1000), body.get('entity_id', '')[-5:]) for at, what, body in CALLS if what == 'scene/turn_on']
    taken = sum(what == 'scene/create' for _, what, _ in CALLS)
    marks = glob.glob(os.path.join(folder, 'closed-program.exe.*'))
    came = [round((float(os.path.basename(m).split('.')[-1]) / 1000 - closed) * 1000) for m in marks]
    last = os.path.join(folder, 'last-end.txt')
    print(f'{left} ms: exit {p.returncode}, places taken {taken}, put back at {back}; program back at {came}; gone after {(gone - closed) * 1000:.0f}')
    print('   left over:', [f for f in ('room-active', 'closed.json') if os.path.exists(os.path.join(folder, f))], '| own account:', open(last).read().split('\n')[:-1] if os.path.exists(last) else None)
    return folder


def guarded():
    folder = os.path.join(HERE, 'homes', f'guard-{int(time.time() * 1000)}')
    os.makedirs(folder)
    exe = os.path.join(folder, 'Guard.exe')
    shutil.copy(MARK, exe)
    end(1500, exe)
    print('   the program was started with', [open(m).read() for m in glob.glob(exe + '.*')])


HOST = newest(T + '/debug/**/host*.exe')
PLUGIN = os.path.join(HERE, 'plugin')
MARK = os.path.join(HERE, 'mark.exe')
os.makedirs(PLUGIN, exist_ok=True)
if not os.path.exists(MARK):  # stands in for programs that are started: leaves a file with the time and what it was given
    subprocess.run(['rustc', '-O', '-o', MARK, os.path.join(TOOLS, 'standin_mark.rs')], check=True)
shutil.copy(newest(T + '/release/**/ViceLights.dll'), os.path.join(PLUGIN, 'ViceLights.asi'))
ha = http.server.ThreadingHTTPServer(('127.0.0.1', 0), HA)
threading.Thread(target=ha.serve_forever, daemon=True).start()
for what in sys.argv[1:]:
    print('==', what)
    {'page': page, 'both': both, 'guarded': guarded}.get(what, lambda: end(int(what)))()
