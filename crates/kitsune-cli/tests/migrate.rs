use std::process::Command;

use kitsune_db::MIGRATOR;
use sqlx::{ConnectOptions, PgPool};

#[sqlx::test(migrations = false)]
async fn migrates_an_empty_database_and_can_run_again(pool: PgPool) {
    let database = pool.connect_options().to_url_lossy();
    let binary = env!("CARGO_BIN_EXE_kit");
    for _ in 0..2 {
        let result = Command::new(binary)
            .arg("migrate")
            .env("KITSUNE__DATABASE_URL", database.as_str())
            .output()
            .expect("run kit migrate");
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }

    let applied: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations WHERE success ORDER BY version")
            .fetch_all(&pool)
            .await
            .expect("read successfully applied migrations");
    let embedded: Vec<_> = MIGRATOR.iter().map(|migration| migration.version).collect();
    assert_eq!(applied, embedded);
}
