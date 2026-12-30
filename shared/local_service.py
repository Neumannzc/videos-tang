"""Loopback transport shared by the read-only collection and the downloader."""
import asyncio
import json
import secrets
import sys
import webbrowser

from aiohttp import web

HOST = "127.0.0.1"
SHARED = {"shared/common.css", "shared/common.js", "shared/mark.svg",
          "shared/landscape.js", "shared/landscape.css"}
HEADERS = {"Cache-Control": "no-store", "X-Content-Type-Options": "nosniff",
           "X-Frame-Options": "DENY", "Referrer-Policy": "no-referrer"}


class LocalService:
    def __init__(self, root, port, name, static):
        self.root, self.port, self.name, self.static = root, port, name, static
        self.origin = f"http://{HOST}:{port}"
        self.token = secrets.token_urlsafe(32)
        self.state = {"status": "idle"}

    async def status(self, request):
        return web.json_response(self.state)

    @web.middleware
    async def local_only(self, request, handler):
        if request.host != f"{HOST}:{self.port}":
            raise web.HTTPForbidden()
        origin = request.headers.get("Origin")
        cors = {}
        if request.path.startswith("/api/"):
            if origin == "null":
                cors = {"Access-Control-Allow-Origin": "null",
                        "Access-Control-Allow-Headers": "Content-Type, X-Tang-Client",
                        "Access-Control-Allow-Methods": "GET, POST, OPTIONS"}
                if request.method == "OPTIONS":
                    return web.Response(status=204, headers=cors)
                if request.headers.get("X-Tang-Client") != self.token:
                    raise web.HTTPForbidden()
            elif (origin not in (None, self.origin) or request.headers.get("X-Tang-Client") != "web"
                  or (request.method == "POST" and origin != self.origin)):
                raise web.HTTPForbidden()
            if request.method == "POST" and request.content_type != "application/json":
                raise web.HTTPUnsupportedMediaType()
        elif request.headers.get("Sec-Fetch-Site") == "cross-site" and request.headers.get("Sec-Fetch-Mode") != "navigate":
            raise web.HTTPForbidden()
        response = await handler(request)
        response.headers.update(HEADERS)
        response.headers.update(cors)
        return response

    def asset(self, name):
        if name in SHARED:
            return self.root.parent / name
        if name in self.static:
            return self.root / name
        raise web.HTTPNotFound()

    async def files(self, request):
        name = request.match_info["name"] or "index.html"
        if name == "favicon.ico":
            return web.Response(status=204)
        path = self.asset(name)
        if path.resolve() != path or not path.is_file():
            raise web.HTTPNotFound()
        return web.FileResponse(path)

    def routes(self, app):
        pass

    def make_app(self):
        app = web.Application(middlewares=[self.local_only], client_max_size=65536)
        app.router.add_get("/api/status", self.status)
        self.routes(app)
        app.router.add_get("/{name:.*}", self.files)
        return app

    async def serve(self):
        runner = web.AppRunner(self.make_app(), access_log=None, handle_signals=True)
        await runner.setup()
        try:
            try:
                await web.TCPSite(runner, HOST, self.port).start()
            except OSError as exc:
                if exc.errno != 98:
                    raise
                print(f"端口 {self.port} 已使用。如果服务已启动，请打开 {self.origin}")
                return
            key = self.root / "assets/local-key.js"
            tmp = key.with_suffix(".tmp")
            tmp.write_text("window.tangKey=" + json.dumps(self.token) + ";\n", encoding="utf-8")
            tmp.chmod(0o600)
            tmp.replace(key)
            print(f"{self.name}已启动  {self.origin}  按 Ctrl+C 停止服务", flush=True)
            if "--open" in sys.argv:
                await asyncio.to_thread(webbrowser.open, self.origin)
            await asyncio.Future()  # AppRunner handles SIGINT and SIGTERM.
        finally:
            await runner.cleanup()

    def run(self):
        try:
            asyncio.run(self.serve())
        except (KeyboardInterrupt, web.GracefulExit):
            pass
