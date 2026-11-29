# Unlucky Strike

Unlucky Strike is a Django-based technology blog and personal project
showcase. It combines long-form blog posts, image galleries, project pages,
ETF/dividend data, and static informational pages in one server-rendered web
application.

## Contents

- [Features](#features)
- [Architecture](#architecture)
- [Technology stack](#technology-stack)
- [Repository structure](#repository-structure)
- [Development setup](#development-setup)
- [Production deployment](#production-deployment)
- [Configuration](#configuration)
- [Operations](#operations)
- [Testing and maintenance](#testing-and-maintenance)
- [Security notes](#security-notes)

## Features

- **Home**: Static pages such as About and Contact.
- **Blog**: Categorized posts, rich-text editing, file uploads, comments, and
  draft/published states.
- **Gallery**: Galleries, ordered photos, tags, likes, and comments.
- **Projects**: Project pages and ETF, dividend, and currency data.
- **Finance dashboard**: Recent DART disclosures through OpenDART when an API
  key is configured; other market feeds require their own providers.
- **Administration**: Django Admin for managing users and application data.
- **SEO and API documentation**: Sitemap, `robots.txt`, `ads.txt`, Swagger UI,
  and ReDoc.
- **Observability**: Grafana is available in the development Compose stack.
- **Production delivery**: Docker Compose, Nginx, Gunicorn, PostgreSQL, and
  Let's Encrypt certificates issued through the AWS Route 53 DNS challenge.

## Architecture

### Logical architecture

```mermaid
flowchart LR
    Browser[Browser] -->|HTTPS| Nginx[Nginx reverse proxy]
    Nginx -->|Dynamic requests| Gunicorn[Gunicorn]
    Gunicorn --> Django[Django WSGI application]
    Django --> Apps[home / blog / gallery / projects]
    Apps --> Database[(PostgreSQL)]
    Django --> Static[Static files volume]
    Django --> Media[Media files volume]
    Nginx --> Static
    Nginx --> Media
    Certbot[Certbot + Route 53 DNS challenge] -->|Renew certificate and HUP| Nginx
    Grafana[Grafana] -.->|Development monitoring| Nginx
```

### Runtime flow

1. Nginx terminates TLS and redirects HTTP traffic to HTTPS.
2. Nginx serves `/static/` and `/media/` directly from shared Docker volumes.
3. Other requests are proxied to the `web` container on port `8000`.
4. Gunicorn loads `main.wsgi:application` and runs the Django application.
5. Django dispatches requests from `main.urls` to the `home`, `blog`,
   `gallery`, or `projects` application.
6. Django reads and writes application data through the configured database
   backend. Production Compose uses PostgreSQL; local fallback settings use
   SQLite when no database environment variables are supplied.
7. Certbot renews certificates every 12 hours. After a successful renewal it
   sends `SIGHUP` to Nginx so the new certificate is loaded without restarting
   the proxy.

The application is a server-rendered Django monolith. The domain apps own
their models, views, templates, URL configuration, migrations, and tests;
`main` provides shared settings, root routing, WSGI/ASGI entry points,
context processors, and sitemap configuration.

## Technology stack

| Layer | Technology |
| --- | --- |
| Application | Python, Django, Django REST Framework |
| Content editing and media | django-ckeditor, Pillow |
| Data and integrations | PostgreSQL, SQLite fallback, Requests, yfinance |
| Application server | Gunicorn |
| Reverse proxy and TLS | Nginx, Certbot, AWS Route 53 DNS challenge |
| Containers | Docker and Docker Compose |
| Monitoring | Grafana (development Compose profile) |
| Frontend | Django templates, CSS, Bootstrap-compatible styling |

## Repository structure

```text
.
├── images/                       # Project screenshots and branding
├── src/
│   ├── Dockerfile                # ARM32v7 Python application image
│   ├── docker-compose.dev.yml    # Local web, PostgreSQL, and Grafana stack
│   ├── docker-compose.yml        # Production web, PostgreSQL, Nginx, Certbot
│   ├── nginx/                    # Nginx image and reverse-proxy configuration
│   ├── certbot/                  # Certbot image with Route 53 plugin
│   ├── requirements.txt          # Python dependencies
│   ├── backup.sh                 # Blog fixture export
│   ├── download.sh               # Local dependency installation helper
│   └── unluckystrike/
│       ├── manage.py              # Django management entry point
│       ├── main/                  # Project settings, root URLs, WSGI/ASGI
│       ├── home/                  # Static pages
│       ├── blog/                  # Blog domain
│       ├── gallery/                # Gallery and photo domain
│       ├── projects/               # Project and financial-data domain
│       ├── config/                 # Legacy uWSGI/Nginx service configuration
│       └── .static/, .media/       # Collected static and uploaded media files
└── data/                          # Local certificate and persistent data mounts
```

## Development setup

### Prerequisites

- Docker and Docker Compose
- Git
- An ARM32v7-compatible Docker runtime for the repository's default
  application image, or a locally adjusted Dockerfile for another platform

### Run the development stack

From the repository root:

```sh
cd src
docker compose -f docker-compose.dev.yml up --build
```

The services are available at:

- Django: <http://localhost:8000>
- PostgreSQL: `localhost:5432`
- Grafana: <http://localhost:3000>

The development Compose file mounts the source tree into the `web` container.
Restart the `web` service after changes if the running Gunicorn process does
not reload them automatically.
Stop the stack with `Ctrl-C`, or run `docker compose -f docker-compose.dev.yml
down`. Add `-v` only when intentionally deleting local database and Grafana
volumes.

The development database also uses PostgreSQL 19 and a separate
`dev_postgres_data_v19` volume. Existing PostgreSQL 14 development data remains
in its old volume and is not copied automatically; use the dump/restore steps
below with `docker-compose.dev.yml` and the development volume name if that data
needs to be retained.

### Run Django commands

```sh
cd src
docker compose -f docker-compose.dev.yml exec web \
  python ./unluckystrike/manage.py migrate
docker compose -f docker-compose.dev.yml exec web \
  python ./unluckystrike/manage.py createsuperuser
docker compose -f docker-compose.dev.yml exec web \
  python ./unluckystrike/manage.py collectstatic --noinput
```

Open the admin site at <http://localhost:8000/admin/>.

## Production deployment

The production stack is defined in `src/docker-compose.yml` and consists of:

- `web`: Django served by Gunicorn on internal port `8000`
- `db`: PostgreSQL 19 with a version-specific named persistent volume
- `nginx`: public ports `80` and `443`, TLS termination, and static/media
  delivery
- `certbot`: certificate renewal using the Route 53 DNS plugin
- `scheduler`: daily finance-data synchronization jobs

### Configure environment files

Create the files referenced by the production Compose file. They are
environment-specific and must not be committed:

- `src/unluckystrike/.env.prod`
- `src/unluckystrike/.env.prod.db`
- `src/unluckystrike/.env.route53`

At minimum, configure a strong `SECRET_KEY`, `DEBUG=0`, the production
`DJANGO_ALLOWED_HOSTS`, database connection variables, and the Route 53
credentials required by the DNS plugin. Restrict the IAM policy to the
necessary hosted zone operations (`ListHostedZones`, `GetChange`, and
`ChangeResourceRecordSets`).

### Upgrade an existing PostgreSQL 14 database

PostgreSQL major versions cannot reuse the previous version's data directory.
The Compose configuration creates a separate
`postgres_data_v19_migration` volume and mounts it at `/var/lib/postgresql`, as
required by the PostgreSQL 18+ image.
The existing PostgreSQL 14 volume is left untouched for backup/rollback.

Build the new Django image, stop writers, and back up the existing database
before starting PostgreSQL 19:

```sh
cd src
docker-compose -f docker-compose.yml pull db
docker-compose -f docker-compose.yml build web scheduler
docker-compose -f docker-compose.yml stop web scheduler
BACKUP="$HOME/unlucky-strike-postgres14.dump"
docker-compose -f docker-compose.yml exec -T db \
  sh -c 'pg_dump -U "$POSTGRES_USER" -Fc "$POSTGRES_DB"' > "$BACKUP"
test -s "$BACKUP"
```

Start the new database and wait until its logs report that it is ready to accept
connections:

```sh
docker-compose -f docker-compose.yml up -d db
docker-compose -f docker-compose.yml logs -f --tail=100 db
```

After it is ready, press `Ctrl+C` to stop following logs and restore the dump,
apply Django migrations, and start the application services:

```sh
BACKUP="$HOME/unlucky-strike-postgres14.dump"
docker-compose -f docker-compose.yml exec -T db \
  sh -c 'pg_restore --exit-on-error --no-owner --no-acl -U "$POSTGRES_USER" -d "$POSTGRES_DB"' \
  < "$BACKUP"
docker-compose -f docker-compose.yml run --rm --no-deps web \
  python ./unluckystrike/manage.py migrate
docker-compose -f docker-compose.yml up -d web scheduler nginx
```

Keep the backup and old volume until the restored application is verified.
Do not run `docker-compose down -v` during this migration; it can remove
persistent database volumes.

### Issue the first certificate and start the stack

Before Nginx starts, issue the initial certificate. Replace the example email
and domain values with the values configured in `src/nginx/nginx.conf`.

```sh
cd src
cp unluckystrike/.env.route53.example unluckystrike/.env.route53
docker compose build certbot
docker compose run --rm --no-deps certbot certonly \
  --dns-route53 \
  --email admin@example.com \
  --agree-tos \
  --no-eff-email \
  --non-interactive \
  -d unluckystrike.com \
  -d www.unluckystrike.com
docker compose up -d --build
```

The certificate files are stored under `data/certbot/conf`. The Nginx
configuration must use the same domain names as the certificate.

To validate renewal without replacing the live certificate:

```sh
docker compose run --rm --no-deps certbot renew --dry-run
```

## Configuration

`src/unluckystrike/main/settings.py` reads the following important variables:

| Variable | Purpose |
| --- | --- |
| `SECRET_KEY` | Django cryptographic signing key |
| `DEBUG` | Enables/disables Django debug mode |
| `DJANGO_ALLOWED_HOSTS` | Space-separated allowed host names |
| `SQL_ENGINE` | Django database backend |
| `SQL_DATABASE` | Database name or SQLite file path |
| `SQL_USER` / `SQL_PASSWORD` | Database credentials |
| `SQL_HOST` / `SQL_PORT` | Database network location |
| `DART_API_KEY` | OpenDART API key used to retrieve recent disclosures |
| `ECOS_API_KEY` | Bank of Korea ECOS API key for USD/KRW and base-rate data |
| `FRED_API_KEY` | FRED API key for daily EIA oil and natural-gas series |
| `DISCORD_WEBHOOK_URL` | Private Discord webhook URL for threshold alerts |

Static files are collected into `.static` and uploaded files are stored in
`.media`. In production, both directories are shared between the `web` and
`nginx` containers through named volumes.

### Enable real DART disclosure data

1. Register for an OpenDART account and issue an API key from the
   [OpenDART portal](https://opendart.fss.or.kr/). The
   [disclosure search API](https://opendart.fss.or.kr/guide/detail.do?apiGrpCd=DS001&apiId=2019001)
   requires this key.
2. Add the key to the ignored environment file used by the web container:
   `src/unluckystrike/.env.dev` for development or
   `src/unluckystrike/.env.prod` for production:

   ```dotenv
   DART_API_KEY=your_40_character_key
   ```

   Never commit the key or paste it into source code. For a local process
   outside Docker, export `DART_API_KEY` in its environment instead.
3. Recreate the web container so it receives the new environment, then open
   `/projects/finance/`:

   ```sh
   cd src
   docker compose -f docker-compose.dev.yml up -d --force-recreate web
   ```

   For production, run `docker compose up -d --force-recreate web` from `src`.
   Restart a local non-Docker Django process after exporting the variable.

The dashboard queries the last seven calendar days, shows up to ten results
ordered newest-first, and caches successful responses for ten minutes. Each
record links to its original DART filing. If the key is missing or OpenDART
returns an error, the page reports that state rather than showing fabricated
data.

This connection covers recent disclosures, and the calendar's IPO subscription
schedule is collected separately from OpenDART's equity-securities report API.
DART keyword/company alert delivery, AI summaries, delayed quotes, and
exchange-rate/rate/commodity feeds still need separate implementations. Do not
describe those sections as live until their provider feeds are connected and
validated.

### Enable the finance calendar

The finance calendar combines upcoming subscription dates from OpenDART's
[equity-securities report API](https://opendart.fss.or.kr/guide/detail.do?apiGrpCd=DS006&apiId=2020054)
with record and payment dates already registered for ETFs. The provider reports
subscription, payment, and allotment-related dates; it does not supply a
confirmed exchange listing date. Dates are shown with their original DART
filing or ETF record as the source.

After setting `DART_API_KEY` as described above, apply migrations and run the
calendar sync at least once:

```sh
cd src
docker compose -f docker-compose.dev.yml exec -T web \
  python ./unluckystrike/manage.py migrate
docker compose -f docker-compose.dev.yml exec -T web \
  python ./unluckystrike/manage.py sync_finance_calendar
```

For production, run the equivalent command from `src`.

```sh
docker compose exec -T web \
  python ./unluckystrike/manage.py sync_finance_calendar
```

Failed provider requests leave the last successful calendar data unchanged and
are reported by the command.

### Register daily finance cron jobs

The production Compose stack runs these commands in a dedicated `scheduler`
container daily at 03:00 Korea time (18:00 UTC). A failed command is retried
hourly until it succeeds; concurrent runs of the same command are prevented.
The scheduler uses the same production environment file as `web`.

Rebuild and start both services:

```sh
docker compose up -d --build web scheduler
```

Follow scheduler output with:

```sh
docker compose logs -f --tail=100 scheduler
```

Keep `DART_API_KEY`, `ECOS_API_KEY`, and `FRED_API_KEY` configured for the jobs.
`DISCORD_WEBHOOK_URL` is also required when a macro alert rule is crossed.

### Enable macro monitoring and Discord alerts

The daily monitor uses the Bank of Korea ECOS for USD/KRW and the Bank of
Korea base rate, plus FRED series sourced from the U.S. Energy Information
Administration for WTI, Brent, and Henry Hub natural gas. These are published
observations, not intraday quotes. FRED links and source attribution are shown
with the values; verify provider terms before redistributing data.

1. Register for an API key from the [Bank of Korea ECOS portal](https://ecos.bok.or.kr/)
   and a [FRED API key](https://fred.stlouisfed.org/docs/api/api_key.html).
2. In your Discord server, create a channel webhook under **Edit Channel >
   Integrations > Webhooks** and copy its URL.
3. Add the values to the ignored environment file used by the web container:
   `src/unluckystrike/.env.dev` or `src/unluckystrike/.env.prod`:

   ```dotenv
   ECOS_API_KEY=your_ecos_key
   FRED_API_KEY=your_fred_key
   DISCORD_WEBHOOK_URL=https://discord.com/api/webhooks/...
   ```

   Never commit these credentials. Recreate the web container after changing
   its environment file.
4. Apply the database migration and run one collection manually:

   ```sh
   cd src
   docker compose -f docker-compose.dev.yml exec -T web \
     python ./unluckystrike/manage.py migrate
   docker compose -f docker-compose.dev.yml exec -T web \
     python ./unluckystrike/manage.py sync_macro_data
   ```

5. In Django Admin, create `Macro alert rule` entries. Select a metric,
   `초과 돌파` or `미만 하락`, and a threshold in that metric's displayed
   unit. The job alerts only when consecutive observations cross the
   threshold; rerunning the job for the same observation will not send it
   twice. Delivery history is available in Admin.
6. The `sync_macro_data` cron runs daily. Its command reports missing keys,
   provider failures, and Discord delivery failures instead of substituting
   sample values.

If the dashboard reports an OpenDART error code, verify that the web process
received the key without printing the secret:

```sh
docker compose -f docker-compose.dev.yml exec -T web \
  python -c 'import os; print(bool(os.environ.get("DART_API_KEY")))'
```

`False` means the key is not in that running container's environment. Update
the correct Compose `env_file` and recreate the container; a simple restart
does not reload changed environment variables. If it is `True`, use the
displayed OpenDART response code to check key validity, access restrictions,
and request limits in the official API guide.

## Operations

### Back up blog data

Run the included helper from `src` while the production stack is running:

```sh
cd src
sh backup.sh
```

This exports the `blog` application data to `src/db_backup.json`. Treat the
result as application data and protect it accordingly.

### Logs and service status

```sh
cd src
docker compose ps
docker compose logs -f web
docker compose logs -f nginx
```

`sh sh/compose-logs.sh` archives the previous 24 hours of Compose logs into
the sibling `logs` directory and removes archives older than seven days. It
requires the Docker Compose v2 plugin (`docker compose`).

Use `docker compose exec web python ./unluckystrike/manage.py check
--deploy` before a production release to identify deployment configuration
issues.

## Testing and maintenance

Run the Django test suite in the development container:

```sh
cd src
docker compose -f docker-compose.dev.yml exec web \
  python ./unluckystrike/manage.py test
```

Apply migrations after model changes:

```sh
docker compose -f docker-compose.dev.yml exec web \
  python ./unluckystrike/manage.py makemigrations
docker compose -f docker-compose.dev.yml exec web \
  python ./unluckystrike/manage.py migrate
```

Do not delete existing migrations or the database as part of normal
development. The `src/unluckystrike/init.sh` script is a destructive
re-initialization helper and should only be used when intentionally rebuilding
a local database.

## Security notes

- Never commit production environment files, private keys, database
  credentials, or Route 53 credentials.
- Keep `DEBUG=0` in production and set an explicit allow-list of hosts.
- The Certbot container mounts `/var/run/docker.sock` so it can signal Nginx.
  Docker socket access is equivalent to broad control over the Docker host;
  run this deployment only on a trusted host.
- Use a least-privilege IAM policy scoped to the required Route 53 hosted zone.
- Protect PostgreSQL and Grafana from public exposure with firewall rules.
- Review uploaded media and backup files as sensitive application data.

## License

This project is distributed under the terms of the [MIT License](LICENSE).
