# Unlucky Strike

Unlucky Strike (https://unluckystrike.com) is a technology blog, photo gallery
and collection of free web tools (calculators, converters, games, an
ETF/dividend and macro finance dashboard). It is one server-rendered Rust web
service backed by PostgreSQL. It replaced the original Django application in
December 2026 with the same URLs, pages and database tables.

## Contents

- [Features](#features)
- [Architecture](#architecture)
- [Repository structure](#repository-structure)
- [Development](#development)
- [Production deployment](#production-deployment)
- [Configuration](#configuration)
- [Finance data jobs](#finance-data-jobs)
- [Operations](#operations)
- [Security notes](#security-notes)

## Features

- **Home**: home portal, About, Contact, Privacy, `/tools/` catalog and site search.
- **Blog**: categorized posts, rich-text content, file attachments, comments
  (with CSRF and a honeypot), draft/published states.
- **Gallery**: galleries, ordered photos, tags, likes, comments and a JSON photo API.
- **Projects**: client-side tools (date, loan, character counter, games,
  webcam test, ...), ETF/dividend pages, system monitoring.
- **Finance dashboard**: OpenDART disclosures and IPO calendar, ETF dividend
  dates, Bank of Korea ECOS, Korea Eximbank, FSC and US agency (BLS, BEA, Treasury, Fed, EIA) series with Discord threshold alerts.
- **Administration**: `/admin/` for posts, categories, comments, galleries,
  photos, tags, ETFs, dividends, currencies and macro alert rules, with a
  TinyMCE editor (served locally from `static/vendor/tinymce`). Existing
  Django user accounts and password hashes keep working.
- **SEO**: canonical URLs, `lang="ko"`, JSON-LD (WebApplication, BlogPosting,
  BreadcrumbList, WebSite), `sitemap.xml`, `robots.txt`, `ads.txt`.

## Architecture

```text
Browser ──HTTPS──> Nginx ──/static, /media──> files on disk
                     │
                     └──proxy──> unluckystrike serve (axum) ──> PostgreSQL
                                                              
unluckystrike scheduler ──daily 18:00 UTC──> OpenDART / ECOS / US agencies ──> PostgreSQL, Discord
```

- Rust 2024, axum 0.8, minijinja templates (Jinja syntax), sqlx (PostgreSQL),
  reqwest with native-tls (vendored OpenSSL), tokio.
- One binary with subcommands: `serve`, `migrate`, `scheduler`,
  `sync-finance-calendar`, `sync-macro-data`, `create-user`, `set-password`,
  `check-templates`.
- Production runs on a Raspberry Pi 4 with 64-bit Raspberry Pi OS. GitHub Actions
  cross-compiles a static `aarch64-unknown-linux-musl` binary, so the Pi never
  compiles Rust.

## Repository structure

```text
src/
  docker-compose.yml        production stack (web, scheduler, db, nginx, certbot)
  docker-compose.dev.yml    local stack
  nginx/                    Nginx image and configuration
  certbot/                  Certbot image with the Route 53 DNS plugin
  backup.sh                 pg_dump before every deploy (src/backups/)
  sh/                       log and vmstat helper scripts
  unluckystrike/            ignored environment files (.env.prod, .env.prod.db, .env.route53)
  server/
    Cargo.toml
    Dockerfile              production runtime image (prebuilt binary)
    Dockerfile.dev          builds from source
    migrations/             sqlx migrations (baseline = schema created by Django)
    src/                    routes, handlers, templates environment, jobs, admin
    templates/              page templates (admin/ for the admin pages)
    static/                 CSS, images, per-tool JS/CSS, vendored TinyMCE
    tests/site.rs           end-to-end test against PostgreSQL
```

## Development

Prerequisites: Rust (stable) and a PostgreSQL database.

```sh
cd src/server
export DATABASE_URL=postgres://user:password@localhost/unluckystrike
cargo run -- migrate
NEW_PASSWORD='choose-a-long-one' cargo run -- create-user admin
DEBUG=1 cargo run -- serve          # http://localhost:8000, also serves /static and /media
```

Tests:

```sh
cargo fmt --check
cargo test                                         # unit tests
TEST_DATABASE_URL=postgres://user@localhost/us_test cargo test   # + end-to-end (resets that DB's public schema)
cargo run -- check-templates
```

With Docker: `cd src && docker compose -f docker-compose.dev.yml up --build`.

## Production deployment

Merging a `develop` → `master` pull request runs
`.github/workflows/deploy.yml`:

1. Cross-compile the aarch64 binary in GitHub Actions.
2. On the Pi: `git pull`, then `backup.sh` (gzip'd `pg_dump` in `src/backups/`, last 14 kept).
3. Copy the binary to `src/server/bin/unluckystrike` (the deploy stops if the Pi's Docker is not `arm64`).
4. `docker compose build web nginx`, `docker compose run --rm --no-deps web migrate`,
   `docker compose up -d` (Compose v2; never `--remove-orphans`, it removes containers started outside this file).

`.github/workflows/ci.yml` runs formatting, unit and end-to-end tests and the
template check on every pull request.

### Environment files

Create these ignored files on the server (never commit them):

- `src/unluckystrike/.env.prod` (web and scheduler)
- `src/unluckystrike/.env.prod.db` (PostgreSQL container)
- `src/unluckystrike/.env.route53` (Certbot; see `.env.route53.example`)

### Issue the first certificate

```sh
cd src
cp unluckystrike/.env.route53.example unluckystrike/.env.route53
docker compose build certbot
docker compose run --rm --no-deps certbot certonly --dns-route53 \
  --email admin@example.com --agree-tos --no-eff-email --non-interactive \
  -d unluckystrike.com -d www.unluckystrike.com
docker compose up -d --build
```

## Configuration

| Variable | Purpose |
| --- | --- |
| `DATABASE_URL` | PostgreSQL URL; if unset it is built from the variables below |
| `SQL_DATABASE` / `SQL_USER` / `SQL_PASSWORD` / `SQL_HOST` / `SQL_PORT` | Database connection (same names as the Django settings) |
| `SECRET_KEY` | Signs login cookies; set a long random value in production |
| `DEBUG` | `1` for development (also serves static/media); default `0` |
| `SITE_URL` | Canonical origin, default `https://unluckystrike.com` |
| `BIND` | Listen address, default `0.0.0.0:8000` |
| `DART_API_KEY` | OpenDART disclosures and IPO calendar |
| `ECOS_API_KEY` | Bank of Korea ECOS (base rate, market and bank rates, foreign portfolio flows) |
| `KOREAEXIM_API_KEY` | Export-Import Bank of Korea (daily exchange rates) |
| `DATA_GO_KR_API_KEY` | data.go.kr (KOSPI/KOSDAQ, weekly customs rates, gold, housing) |
| `EIA_API_KEY` | US Energy Information Administration (WTI, Brent, Henry Hub) |
| `BEA_API_KEY` | US Bureau of Economic Analysis (PCE prices) |
| `DISCORD_WEBHOOK_URL` | Private webhook for macro threshold alerts |

Old Django-only variables (`SQL_ENGINE`, `DJANGO_ALLOWED_HOSTS`) are ignored.

## Finance data jobs

The `scheduler` service runs `sync-finance-calendar` and `sync-macro-data`
daily at 03:00 KST (18:00 UTC) and retries a failed job hourly. Run one by hand:

```sh
cd src
docker compose run --rm --no-deps web sync-finance-calendar
docker compose run --rm --no-deps web sync-macro-data
docker compose logs -f --tail=100 scheduler
```

Missing keys, provider failures and Discord delivery failures are reported
instead of being replaced with sample values. Create macro alert rules in
`/admin/` (metric, `초과 돌파` or `미만 하락`, threshold). An alert is sent
once per crossing observation; delivery history is visible in the admin.

## Operations

```sh
cd src
docker compose ps
docker compose logs -f --tail=100 web
docker compose run --rm --no-deps web set-password <username>   # reads the new password from stdin
```

Database dumps from each deploy are in `src/backups/`.

## Security notes

- Never commit environment files, private keys, database or Route 53 credentials.
- Set `SECRET_KEY` in production; the server logs a warning if it is missing.
- The Certbot container mounts `/var/run/docker.sock` to signal Nginx, which
  is equivalent to broad Docker host control. Run only on a trusted host.
- Keep PostgreSQL off the public internet.
- Treat uploaded media and database dumps as sensitive data.

## License

The source is available under the
[PolyForm Noncommercial License 1.0.0](LICENSE): anyone may use, change and
share it for noncommercial purposes. Commercial use needs separate permission
from the copyright holder.

- Versions up to commit `02651c2090` were published under the MIT License, and
  copies of those versions stay under it.
- Third-party material keeps its own license. TinyMCE in
  `src/server/static/vendor/tinymce` is GPL-2.0-or-later (see its `license.md`).
- `src/server/static/js/admin-form.js`, which runs together with TinyMCE, may
  also be used under GPL-2.0-or-later.
