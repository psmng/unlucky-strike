use std::io::{BufRead, Write};

use unluckystrike::{DbRole, MIGRATOR, auth, config::Config, connect, connect_as, jobs, router, state};

/// The release binary is a static musl build, and musl's own malloc is slow
/// with several threads: pages rendered 3-7 times slower than the same code
/// on glibc (measured 2026-12-12, e.g. 1,600 vs 10,900 requests/s for a tool
/// page on 4 cores). mimalloc brings the musl build back to glibc speed.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

const USAGE: &str = "usage: unluckystrike <command>

commands:
  serve                     run the web server (default)
  migrate                   apply database migrations
  scheduler                 run the data jobs on their schedule (see jobs/scheduler.rs) and admin run requests
  sync-finance-calendar     fetch OpenDART IPO schedules now
  sync-macro-data           fetch ECOS and EIA observations and send alerts now
  sync-exchange-rates       fetch exchange rates (한국수출입은행 daily, 관세청 weekly) now (backfills 2 years)
  sync-interest-rates       fetch ECOS interest rates now (backfills 2y daily, 10y monthly)
  sync-market-data          fetch oil, US rates and US indicators (EIA, Treasury, Fed, BLS, BEA) now (backfills 2-10 years)
  sync-stock-index          fetch KOSPI/KOSDAQ closes (금융위원회, data.go.kr) now (backfills from 2020)
  sync-market-funds         fetch investor deposits and credit balances (금융투자협회, data.go.kr) now (backfills 2 years)
  sync-gold-price           fetch KRX gold prices (금융위원회, data.go.kr) now (backfills 2 years)
  sync-world-data           fetch real exchange rates, policy rates, house prices, household debt (BIS), futures positions (CFTC) now
  sync-econ-results         fetch the outcomes of past finance calendar events (한국은행, BLS, BEA, Fed) now
  sync-financial-products   fetch deposit/savings/loan products (FSS finlife) now
  sync-disclosures          fetch the latest OpenDART disclosures now
  sync-analytics            fetch GA4 and Search Console data for the last 5 days now
  sync-indexnow             send new/changed sitemap URLs to IndexNow (Bing, Naver) now
  sync-apt-subscriptions    fetch 청약홈 APT notices, types, competition rates and scores now
  sync-apt-trades           fetch apartment trade prices per 시군구 now (backfills 2 years over a few runs)
  sync-apt-rents            fetch apartment 전월세 contracts per 시군구 now (backfills 13 months over a few runs)
  sync-apt-complexes        rebuild the per-complex apartment pages from the stored trades and rents now (no API calls)
  sync-lotto                fetch 로또 6/45 winning numbers and prizes (동행복권) now (backfills every round)
  sync-releases             fetch the releases of incoming (GitHub) now
  sync-price-index          fetch the weekly apartment price index from 한국부동산원 R-ONE now (backfills 2 years)
                            (sync-* refuses to start while the scheduler runs the same job. The run-now
                            button on /admin/system/jobs/<job>/ asks the scheduler instead)
  send-test-alert           post a test message to the server alert Discord webhook
  backfill-analytics [days] fetch GA4 and Search Console data for the last N days (default 90, max 480)
  create-user <username>    create an admin user (password from stdin)
  set-password <username>   change a user's password (password from stdin)
  check-templates           load every template (used in tests/CI)
  strip-photo-location      remove GPS location from photos already under MEDIA_DIR
  make-thumbnails           make the missing 640/1440 px copies of gallery photos under MEDIA_DIR/gallery
  store-inline-images       move photos embedded in blog posts (base64) to files under MEDIA_DIR/uploads/inline
                            (every deploy runs it; the old text stays in the post's edit history)
  prune-gallery-files [--delete]  list (or delete) files under MEDIA_DIR/gallery that no photo uses";

fn read_password() -> anyhow::Result<String> {
    if let Ok(p) = std::env::var("NEW_PASSWORD") {
        return Ok(p);
    }
    eprint!("Password: ");
    std::io::stderr().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    let password = line.trim_end_matches(['\r', '\n']).to_string();
    anyhow::ensure!(password.chars().count() >= 10, "password must be at least 10 characters");
    Ok(password)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,sqlx=warn,tower_http=warn".into()))
        .init();
    let config = Config::from_env();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("serve");

    match command {
        "serve" => {
            if !config.debug && config.secret_key == "dev" {
                tracing::warn!("SECRET_KEY is not set; login cookies are signed with a default key");
            }
            let db = connect(&config).await?;
            tokio::spawn(jobs::alerts::watch_scheduler(db.clone(), config.clone()));
            tokio::spawn(jobs::monitor::record_web_forever(db.clone()));
            let bind = config.bind.clone();
            let app = router(state(config, db));
            let listener = tokio::net::TcpListener::bind(&bind).await?;
            tracing::info!("listening on {bind}");
            axum::serve(listener, app).with_graceful_shutdown(shutdown()).await?;
        }
        "migrate" => {
            let db = connect_as(&config, DbRole::Admin).await?;
            MIGRATOR.run(&db).await?;
            println!("Migrations applied.");
        }
        "scheduler" => {
            let mut stop = std::pin::pin!(shutdown());
            let db = tokio::select! {
                db = connect_as(&config, DbRole::Jobs) => db?,
                _ = &mut stop => return Ok(()),
            };
            jobs::scheduler::run(db, config, stop).await?;
        }
        cmd if cmd.starts_with("sync-") && jobs::scheduler::info(&cmd.replace('-', "_")).is_some() => {
            let db = connect_as(&config, DbRole::Jobs).await?;
            let job = command.replace('-', "_");
            let trigger = jobs::scheduler::Trigger::Manual;
            match jobs::monitor::run_recorded(&job, trigger, &db, &jobs::http_client(), &config).await {
                Err(jobs::monitor::RunError::Busy) => {
                    let since = jobs::monitor::running_since(&db, &job)
                        .await?
                        .map(|since| since.with_timezone(&chrono_tz::Asia::Seoul).format(" (started %Y-%m-%d %H:%M KST)").to_string());
                    anyhow::bail!("{job} is already running{}; wait for it to finish", since.unwrap_or_default());
                }
                result => result?,
            }
        }
        "send-test-alert" => {
            let lines = ["🧪 테스트 알림입니다. 서버에 문제가 생기면 이 채널로 알려 드립니다.".to_string()];
            jobs::alerts::post(&jobs::http_client(), &config.server_alert_webhook_url, &config.site_url, &lines)
                .await
                .map_err(|e| anyhow::anyhow!(e))?;
            println!("Test alert sent.");
        }
        "backfill-analytics" => {
            let days = match args.get(1) {
                Some(n) => n.parse::<i64>().map_err(|_| anyhow::anyhow!("days must be a number\n\n{USAGE}"))?,
                None => jobs::analytics::BACKFILL_DAYS,
            };
            anyhow::ensure!((1..=jobs::analytics::MAX_DAYS).contains(&days), "days must be 1-{}", jobs::analytics::MAX_DAYS);
            let db = connect_as(&config, DbRole::Jobs).await?;
            jobs::analytics::sync(&db, &config, days).await?;
        }
        "strip-photo-location" => {
            let (checked, cleaned) = strip_media_location(&config.media_dir)?;
            println!("Checked {checked} images, removed location from {cleaned}.");
        }
        "make-thumbnails" => {
            let root = config.media_dir.clone();
            let mut stack = vec![root.join("gallery")];
            let (mut photos, mut written, mut failed) = (0, 0, 0);
            while let Some(dir) = stack.pop() {
                let Ok(entries) = std::fs::read_dir(&dir) else { continue };
                for entry in entries {
                    let path = entry?.path();
                    if path.is_dir() {
                        stack.push(path);
                        continue;
                    }
                    let Some(relative) = path.strip_prefix(&root).ok().and_then(|p| p.to_str()).map(String::from) else { continue };
                    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
                    if unluckystrike::thumbs::is_variant(&relative) || !["jpg", "jpeg", "png", "gif", "webp", "bmp"].contains(&ext.as_str())
                    {
                        continue;
                    }
                    photos += 1;
                    match unluckystrike::thumbs::make_variants(&root, &relative) {
                        Ok(n) => written += n,
                        Err(e) => {
                            failed += 1;
                            eprintln!("{relative}: {e:#}");
                        }
                    }
                }
            }
            println!("Checked {photos} photos, wrote {written} copies, {failed} failed.");
        }
        "store-inline-images" => {
            let db = connect_as(&config, DbRole::Admin).await?;
            let (posts, images, saved) = unluckystrike::post_html::store_inline_images(&db, &config.media_dir).await?;
            println!("Moved {images} images out of {posts} posts ({:.1} MB less HTML).", saved as f64 / 1_048_576.0);
        }
        "prune-gallery-files" => {
            let db = connect_as(&config, DbRole::Admin).await?;
            let orphans = unluckystrike::handlers::gallery::orphan_gallery_files(&db, &config.media_dir).await?;
            let delete = args.iter().any(|a| a == "--delete");
            let mut bytes = 0u64;
            for relative in &orphans {
                let path = config.media_dir.join(relative);
                bytes += std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                if delete {
                    std::fs::remove_file(&path)?;
                }
                println!("{}{relative}", if delete { "deleted " } else { "" });
            }
            let mb = bytes as f64 / 1_048_576.0;
            if delete {
                println!("Deleted {} unused files ({mb:.1} MB).", orphans.len());
            } else {
                println!("{} unused files ({mb:.1} MB). Run with --delete to remove them.", orphans.len());
            }
        }
        "create-user" | "set-password" => {
            let username = args.get(1).ok_or_else(|| anyhow::anyhow!("{USAGE}"))?;
            let db = connect_as(&config, DbRole::Admin).await?;
            let password = read_password()?;
            let hash = auth::make_password(&password);
            if command == "create-user" {
                sqlx::query(
                    "INSERT INTO auth_user (password, is_superuser, username, first_name, last_name, email, is_staff, is_active, date_joined)
                     VALUES ($1, true, $2, '', '', '', true, true, now())",
                )
                .bind(&hash)
                .bind(username)
                .execute(&db)
                .await?;
                println!("Created admin user {username}.");
            } else {
                let n = sqlx::query("UPDATE auth_user SET password = $1 WHERE username = $2")
                    .bind(&hash)
                    .bind(username)
                    .execute(&db)
                    .await?
                    .rows_affected();
                anyhow::ensure!(n == 1, "no user named {username}");
                println!("Password changed for {username}.");
            }
        }
        "check-templates" => {
            let env = unluckystrike::templates::build_env(&config);
            let mut failed = false;
            for entry in std::fs::read_dir(&config.template_dir)?.chain(std::fs::read_dir(config.template_dir.join("admin"))?) {
                let path = entry?.path();
                if path.is_file() {
                    let name = path.strip_prefix(&config.template_dir)?.to_string_lossy().replace('\\', "/");
                    if let Err(e) = env.get_template(&name) {
                        eprintln!("{name}: {e:#}");
                        failed = true;
                    }
                }
            }
            anyhow::ensure!(!failed, "template errors");
            println!("All templates load.");
        }
        "-h" | "--help" | "help" => println!("{USAGE}"),
        other => anyhow::bail!("unknown command {other}\n\n{USAGE}"),
    }
    Ok(())
}

/// Resolves on Ctrl-C or SIGTERM. `docker stop` (and so every deploy) sends
/// SIGTERM; as PID 1 the process would otherwise ignore it and be killed
/// after 10 seconds with requests still in flight.
async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = term => {},
    }
    tracing::info!("shutting down");
}

/// Remove GPS data from every image under the media folder (photos stored
/// before uploads were cleaned). Files are rewritten only when they change,
/// through a temporary file so a crash never leaves half a photo.
fn strip_media_location(root: &std::path::Path) -> anyhow::Result<(usize, usize)> {
    let (mut checked, mut cleaned) = (0, 0);
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            let ext = path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
            if !["jpg", "jpeg", "png", "webp"].contains(&ext.as_str()) {
                continue;
            }
            checked += 1;
            if let Some(out) = unluckystrike::photometa::strip_location(&std::fs::read(&path)?) {
                let tmp = path.with_extension(format!("{ext}.tmp"));
                std::fs::write(&tmp, out)?;
                std::fs::rename(&tmp, &path)?;
                cleaned += 1;
                println!("cleaned {}", path.display());
            }
        }
    }
    Ok((checked, cleaned))
}
