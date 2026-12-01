# BooksCraft web edition — running it in Docker

BooksCraft also runs in the browser. One container serves the app and keeps the books.
People open a web address, sign in, and work on the same set of books. Every change is
saved to the server as it happens.

## 1. Build and start

```sh
docker build -t bookscraft .
docker run -d --name bookscraft --restart unless-stopped \
  -p 127.0.0.1:8080:8080 \
  -v bookscraft-data:/data \
  -e BOOKSCRAFT_USERS="alex:a-long-password,jordan:another-long-password" \
  -e BOOKSCRAFT_PUBLIC_URL="https://books.example.com" \
  bookscraft
```

Or edit `docker-compose.yml` and run `docker compose up -d --build`.

Open <http://localhost:8080> on that machine and sign in. On the first start the container
creates the sample company "BooksCraft Inc." Set `BOOKSCRAFT_SEED=blank` before the
first start to begin with empty books instead.

The container will not start until a sign-in method is set (section 3).

## 2. Point a web address (URL) at it

Give BooksCraft its own web address through a reverse proxy that handles HTTPS. Always use
HTTPS on the internet, because passwords and books travel over this connection.

**Caddy** fetches HTTPS certificates automatically:

```
books.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

**nginx:**

```nginx
server {
    server_name books.example.com;
    listen 443 ssl;
    # ssl_certificate ... ; ssl_certificate_key ... ;
    client_max_body_size 30m;            # document uploads are limited to 25 MB
    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_set_header Host $host;
        proxy_read_timeout 60s;
    }
}
```

Next, point the domain's DNS record (A or AAAA) at the server and set
`BOOKSCRAFT_PUBLIC_URL` to the address.

**Sub-path instead of a domain** (for example `https://example.com/books/`): set
`BOOKSCRAFT_BASE_PATH=/books`, then have the proxy pass `/books/` through unchanged,
for example `location /books/ { proxy_pass http://127.0.0.1:8080; }`. The app uses
relative links, so it works under any path.

## 3. Sign-in

| Setting | What it does |
|---|---|
| `BOOKSCRAFT_USERS="alex:pw,jordan:pw"` | Built-in sign-in (the browser asks for a login and password). Each login must match a user id in the books. Passwords need at least 8 characters. |
| `BOOKSCRAFT_AUTH=proxy` | An apps platform or single-sign-on proxy signs people in and passes the login in a header (default `X-Forwarded-User`, change it with `BOOKSCRAFT_PROXY_HEADER`). **Only use this when the container is reachable through that proxy alone.** Otherwise anyone could send the header. |
| `BOOKSCRAFT_USER_MAP="their-login=alex"` | Translates platform logins to BooksCraft user ids. |
| `BOOKSCRAFT_AUTH=none` | No sign-in. Anyone who can reach the address can change the books. Use it for local demos only. |

The demo users are `alex` (Super Administrator), `jordan` (Finance Administrator), `sam`
(Accountant), `casey` (AP Clerk), `riley` (AR Clerk), `morgan` (Analyst) and `taylor`
(Auditor). Blank books start with the same seven people. Change anyone's role in the app
under **Settings → Accounting Permissions**. To give a real person one of these seats,
give them that login, or map their platform login with `BOOKSCRAFT_USER_MAP`.

**Embedding in another site or apps platform:** by default the app can only be framed by its
own address. Allow the platform with
`BOOKSCRAFT_FRAME_ANCESTORS="'self' https://platform.example.com"`.

## 4. Backups and restore

- The books live in the `/data` volume. Keep that volume when you upgrade.
- To keep the books in a folder on the host instead (`-v /srv/bookscraft:/data`), give that
  folder to the container's user first: `sudo chown 10001 /srv/bookscraft`.
- The server makes an automatic backup before the first change of each day.
- An administrator can also make one under **Settings → Backups & Data** with **Back up
  now**, or download a copy of the books there.
- To restore a backup:

  ```sh
  docker exec bookscraft ls /data/backups
  docker exec bookscraft bookscraft-server --restore /data/backups/<file>.json
  docker restart bookscraft
  ```

  The current books are backed up before they are replaced.
- To start over with fresh books, stop the container, delete the volume
  (`docker volume rm bookscraft-data`), and start again.

## 5. Upgrading

```sh
docker build -t bookscraft . && docker rm -f bookscraft && docker run ... (same command as above)
```

## 6. Settings reference

| Variable | Default | Meaning |
|---|---|---|
| `BOOKSCRAFT_ADDR` | `0.0.0.0:8080` | Address and port inside the container |
| `BOOKSCRAFT_DATA` | `/data` | Where the books, documents and backups are kept |
| `BOOKSCRAFT_WEB_DIR` | `/app/web` | The browser app files |
| `BOOKSCRAFT_BASE_PATH` | (none) | Serve under a sub-path, for example `/books` |
| `BOOKSCRAFT_PUBLIC_URL` | (none) | The address people use (shown in the app) |
| `BOOKSCRAFT_AUTH` | `basic` when users are set | `basic`, `proxy` or `none` |
| `BOOKSCRAFT_USERS` | (none) | `login:password,...` for built-in sign-in |
| `BOOKSCRAFT_PROXY_HEADER` | `X-Forwarded-User` | Header carrying the login in proxy mode |
| `BOOKSCRAFT_USER_MAP` | (none) | `platform-login=user-id,...` |
| `BOOKSCRAFT_SEED` | `demo` | First start: `demo` or `blank` |
| `BOOKSCRAFT_FRAME_ANCESTORS` | `'self'` | Sites allowed to embed the app |

## What the server checks

Every save is checked by the server before it is stored:

- Each part of the books that changed must be one the signed-in person's role may change.
  For example, an auditor can't touch invoices, and an AR clerk can't change bills.
- Newly posted ledger entries need the posting permission for their kind.
  For example, only roles that may post journal entries can add a posted manual entry.
- Posted entries can't be edited (only reversed), and entries can't be deleted.
- The audit trail can't be rewritten, and new audit records must be in the signed-in person's name.
- A change may not introduce new integrity problems.
- Changes to users and roles need the permission to manage permissions.
- If two people edit at once, the second save is caught. That person is asked to load the
  latest books and redo the change.

Finer rules inside an area (such as "the person who created a bill can't also approve it")
are applied by the app in the browser. The server applies the area-level rules above. Give
logins only to people you trust with the books at their role's level.

## Building without Docker

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.127 --locked
cargo build --release --lib --target wasm32-unknown-unknown --no-default-features --features web
wasm-bindgen --target web --no-typescript --out-dir web/pkg target/wasm32-unknown-unknown/release/bookscraft.wasm
cargo build --release --no-default-features --bin bookscraft-server
BOOKSCRAFT_DATA=./data BOOKSCRAFT_WEB_DIR=./web BOOKSCRAFT_USERS="alex:a-long-password" \
  ./target/release/bookscraft-server
```
