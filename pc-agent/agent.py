"""XR Hub PC agent: приймає з домашньої мережі команди живлення (вимкнути, перезавантажити, сон).

Запуск: pythonw agent.py   (без вікна; автозапуск через start_agent.vbs у папці «Автозавантаження»)

GET  /ping            -> {"ok": true, ...}           без токена, для перевірки «ПК увімкнений»
GET  /pair            -> {"token": "..."}           лише один раз, лише з LAN, лише 15 хв після першого запуску
POST /power {"action": "shutdown|restart|sleep|lock|cancel"}   заголовок X-Token обов'язковий
"""
import json
import os
import secrets
import socket
import subprocess
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HERE = os.path.dirname(os.path.abspath(__file__))
CFG_PATH = os.path.join(HERE, "config.json")
LOG_PATH = os.path.join(HERE, "agent.log")
PORT = 8765
PAIR_WINDOW = 15 * 60
STARTED = time.time()

NO_WINDOW = 0x08000000 if sys.platform == "win32" else 0
ACTIONS = {
    "shutdown": ["shutdown", "/s", "/t", "30", "/c", "XR Hub: ПК вимкнеться через 30 секунд"],
    "restart": ["shutdown", "/r", "/t", "30", "/c", "XR Hub: перезавантаження через 30 секунд"],
    "cancel": ["shutdown", "/a"],
    "sleep": ["rundll32.exe", "powrprof.dll,SetSuspendState", "0,1,0"],
    "lock": ["rundll32.exe", "user32.dll,LockWorkStation"],
}


def log(msg: str) -> None:
    line = time.strftime("%Y-%m-%d %H:%M:%S ") + msg
    try:
        with open(LOG_PATH, "a", encoding="utf-8") as f:
            f.write(line + "\n")
    except OSError:
        pass


def load_cfg() -> dict:
    try:
        with open(CFG_PATH, encoding="utf-8") as f:
            cfg = json.load(f)
    except (OSError, ValueError):
        cfg = {}
    if not cfg.get("token"):
        cfg = {"token": secrets.token_urlsafe(24), "paired": False}
        save_cfg(cfg)
    return cfg


def save_cfg(cfg: dict) -> None:
    with open(CFG_PATH, "w", encoding="utf-8") as f:
        json.dump(cfg, f, indent=2)


CFG = load_cfg()


def is_lan(ip: str) -> bool:
    if ip.startswith(("192.168.", "10.", "127.")):
        return True
    if ip.startswith("172."):
        try:
            return 16 <= int(ip.split(".")[1]) <= 31
        except ValueError:
            return False
    return False


class Handler(BaseHTTPRequestHandler):
    server_version = "XRHubAgent/1.0"

    def log_message(self, *args):  # тиша в консолі; важливе пишемо в agent.log
        pass

    def reply(self, code: int, body: dict) -> None:
        data = json.dumps(body, ensure_ascii=False).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def client_ok(self) -> bool:
        if not is_lan(self.client_address[0]):
            self.reply(403, {"error": "only LAN"})
            return False
        return True

    def do_GET(self):
        if not self.client_ok():
            return
        if self.path == "/ping":
            self.reply(200, {"ok": True, "host": socket.gethostname(),
                             "uptime": int(time.time() - STARTED), "paired": CFG.get("paired", False)})
        elif self.path == "/pair":
            if CFG.get("paired"):
                self.reply(409, {"error": "already paired; delete config.json to pair again"})
            elif time.time() - STARTED > PAIR_WINDOW:
                self.reply(403, {"error": "pairing window closed; restart the agent"})
            else:
                CFG["paired"] = True
                CFG["paired_with"] = self.client_address[0]
                save_cfg(CFG)
                log(f"paired with {self.client_address[0]}")
                self.reply(200, {"token": CFG["token"]})
        else:
            self.reply(404, {"error": "not found"})

    def do_POST(self):
        if not self.client_ok():
            return
        if self.path != "/power":
            self.reply(404, {"error": "not found"})
            return
        if not secrets.compare_digest(self.headers.get("X-Token", ""), CFG["token"]):
            log(f"bad token from {self.client_address[0]}")
            self.reply(401, {"error": "bad token"})
            return
        try:
            length = int(self.headers.get("Content-Length", "0"))
            action = json.loads(self.rfile.read(length) or b"{}").get("action", "")
        except (ValueError, AttributeError):
            action = ""
        cmd = ACTIONS.get(action)
        if not cmd:
            self.reply(400, {"error": "unknown action", "allowed": list(ACTIONS)})
            return
        log(f"action {action} from {self.client_address[0]}")
        self.reply(200, {"ok": True, "action": action})
        # спершу відповідаємо, потім виконуємо (сон/вимкнення можуть «з'їсти» відповідь)
        subprocess.Popen(cmd, creationflags=NO_WINDOW)


def main():
    try:
        srv = ThreadingHTTPServer(("0.0.0.0", PORT), Handler)
    except OSError:
        log("port busy — agent already running?")
        return
    log(f"agent started on :{PORT}")
    srv.serve_forever()


if __name__ == "__main__":
    main()
