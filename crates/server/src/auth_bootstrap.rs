use std::{
  fs,
  io::Write as _,
  path::{Path, PathBuf},
};

use circus_common::{
  Database,
  GlobalRole,
  PgPool,
  models::CreateUser,
  repo::{api_keys, users},
  validate_schema,
};
use circus_config::Config;
use misstep::{Result, ResultExt as _, report};
use pound::Parse;
use regex::Regex;
use rpassword::prompt_password;
use tempfile::NamedTempFile;

use crate::{cli::email_regex, routes::auth::generate_api_key};

#[derive(Parse)]
pub enum Command {
  /// Create the first admin API key.
  ApiKey {
    /// Name for the API key.
    #[pound(long)]
    name: String,

    /// New file in which to save the key. Never overwrites a file.
    #[pound(long, value_name = "FILE")]
    key_out: PathBuf,
  },
  /// Create the first local admin user.
  User {
    /// Login name for the admin user.
    #[pound(long)]
    username: String,

    /// Email address for the admin user.
    #[pound(long)]
    email: String,

    /// Read the password from this file instead of prompting.
    #[pound(long, value_name = "FILE")]
    password_file: Option<PathBuf>,
  },
}

pub async fn run(config: &Config, command: Command) -> Result<()> {
  let db = Database::new(config.database.clone()).await?;
  let result = run_command(db.pool(), config, command).await;
  db.close();

  result
}

#[expect(clippy::print_stdout, reason = "CLI command reports its result")]
async fn run_command(
  pool: &PgPool,
  config: &Config,
  command: Command,
) -> Result<()> {
  {
    let client = pool.get().await?;
    validate_schema(&client).await.context(
      "could not validate the schema; run `circusctl migrate up` first",
    )?;
  }

  match command {
    Command::ApiKey { name, key_out } => {
      create_key(pool, &name, &key_out).await?;
      println!("Created admin API key; saved to {}", key_out.display());
    },
    Command::User {
      username,
      email,
      password_file,
    } => {
      let regex = email_regex(config)?;
      let password = read_password(password_file.as_deref())?;
      let user = CreateUser {
        username,
        email,
        password,
        full_name: None,
        role: Some(GlobalRole::Admin),
      };

      create_user(pool, &user, regex.as_ref()).await?;
      println!("Created local admin user {}", user.username);
    },
  }

  Ok(())
}

fn read_password(path: Option<&Path>) -> Result<String> {
  if let Some(path) = path {
    let mut password = fs::read_to_string(path)
      .with_context(|| format!("reading password file {}", path.display()))?;

    if let Some(line) = password.strip_suffix('\n') {
      let line = line.strip_suffix('\r').unwrap_or(line);
      password.truncate(line.len());
    }

    return Ok(password);
  }

  let password = prompt_password("Admin password: ").context(
    "could not prompt for a password; pass --password-file for automation",
  )?;
  let confirmation = prompt_password("Confirm admin password: ")?;

  if password != confirmation {
    return Err(report!("Passwords do not match"));
  }

  Ok(password)
}

async fn create_key(pool: &PgPool, name: &str, path: &Path) -> Result<()> {
  let mut client = pool.get().await?;
  let tx = client.transaction().await?;

  // Lock out other writers between checking for an admin and inserting one.
  tx.batch_execute("LOCK TABLE api_keys IN SHARE ROW EXCLUSIVE MODE")
    .await?;

  let admin_role = GlobalRole::Admin.as_str();
  let query = "SELECT EXISTS (SELECT 1 FROM api_keys WHERE role = $1)";
  let row = tx.query_one(query, &[&admin_role]).await?;
  let admin_exists: bool = row.get(0);

  if admin_exists {
    return Err(report!(
      "An admin API key already exists; use `circusctl admin api-keys create` \
       for additional keys"
    ));
  }

  let (key, hash) = generate_api_key()?;
  api_keys::create_with(&tx, name, &hash, GlobalRole::Admin).await?;

  // Save the key before committing so a file error rolls back the insert.
  let dir = path
    .parent()
    .filter(|parent| !parent.as_os_str().is_empty())
    .unwrap_or_else(|| Path::new("."));

  let mut file = NamedTempFile::new_in(dir).with_context(|| {
    format!("creating temporary API key file in {}", dir.display())
  })?;
  writeln!(file, "{key}").context("writing API key file")?;
  file.as_file().sync_all().context("syncing API key file")?;
  file.persist_noclobber(path).with_context(|| {
    format!("saving API key without overwriting {}", path.display())
  })?;

  // Leave the file in place if the outcome of COMMIT is unknown.
  tx.commit().await.with_context(|| {
    format!(
      "could not confirm the database commit; the API key file was kept at {}",
      path.display()
    )
  })?;

  Ok(())
}

async fn create_user(
  pool: &PgPool,
  user: &CreateUser,
  email_regex: Option<&Regex>,
) -> Result<()> {
  let mut client = pool.get().await?;
  let tx = client.transaction().await?;

  tx.batch_execute("LOCK TABLE users IN SHARE ROW EXCLUSIVE MODE")
    .await?;

  let admin_role = GlobalRole::Admin.as_str();
  let query = "SELECT EXISTS (SELECT 1 FROM users WHERE role = $1)";
  let row = tx.query_one(query, &[&admin_role]).await?;
  let admin_exists: bool = row.get(0);

  if admin_exists {
    return Err(report!(
      "An admin user already exists; use `circusctl admin users create` for \
       additional users"
    ));
  }

  users::create_with(&tx, user, email_regex).await?;
  tx.commit().await?;

  Ok(())
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "test fixture and assertions")]
mod tests {
  #[cfg(unix)] use std::os::unix::fs::PermissionsExt as _;
  use std::{env, process};

  use circus_common::{
    build_pool,
    install_crypto_provider,
    models::LoginCredentials,
    run_migrations,
  };
  use tempfile::tempdir;
  use url::Url;

  use super::*;
  use crate::routes::auth::hash_api_key;

  #[tokio::test]
  async fn first_admin_credentials_are_usable_and_cannot_be_recreated()
  -> Result<()> {
    let Ok(url) = env::var("TEST_DATABASE_URL") else {
      return Ok(());
    };
    install_crypto_provider().unwrap();
    let mut url = Url::parse(&url).unwrap();
    url.set_path(&format!("/circus_auth_bootstrap_{}", process::id()));
    run_migrations(url.as_str()).await.unwrap();
    let pool = build_pool(url.as_str(), 5).unwrap();
    let dir = tempdir().unwrap();

    // Failing to deliver the secret must not consume the first-key slot.
    let occupied = dir.path().join("occupied");
    fs::write(&occupied, "keep me").unwrap();
    assert!(create_key(&pool, "initial", &occupied).await.is_err());
    assert_eq!(fs::read_to_string(&occupied).unwrap(), "keep me");
    assert!(api_keys::list(&pool).await.unwrap().is_empty());

    let first = dir.path().join("first");
    let second = dir.path().join("second");
    let (first_result, second_result) = tokio::join!(
      create_key(&pool, "first", &first),
      create_key(&pool, "second", &second),
    );

    let (winner, loser, rejection) = match (first_result, second_result) {
      (Ok(()), Err(err)) => (&first, &second, err),
      (Err(err), Ok(())) => (&second, &first, err),
      results => {
        return Err(report!("expected one API key to be created: {results:?}"));
      },
    };
    assert!(rejection.to_string().contains("already exists"));
    assert!(!loser.exists());

    #[cfg(unix)]
    assert_eq!(
      fs::metadata(winner).unwrap().permissions().mode() & 0o077,
      0
    );
    let secret = fs::read_to_string(winner).unwrap();
    let hash = hash_api_key(secret.trim_end());
    let key = api_keys::get_by_hash(&pool, &hash).await.unwrap().unwrap();
    assert_eq!(key.role, GlobalRole::Admin);

    let file = dir.path().join("password");
    fs::write(&file, "Safe test password 123!\r\n").unwrap();
    let password = read_password(Some(&file)).unwrap();
    assert_eq!(password, "Safe test password 123!");
    let user = CreateUser {
      username: "bootstrap".into(),
      email: "bootstrap@example.org".into(),
      password,
      full_name: None,
      role: Some(GlobalRole::Admin),
    };
    let other = CreateUser {
      username: "other".into(),
      email: "other@example.org".into(),
      ..user.clone()
    };

    let (user_result, other_result) = tokio::join!(
      create_user(&pool, &user, None),
      create_user(&pool, &other, None),
    );

    let (winner, rejection) = match (user_result, other_result) {
      (Ok(()), Err(err)) => (user, err),
      (Err(err), Ok(())) => (other, err),
      results => {
        return Err(report!(
          "expected one admin user to be created: {results:?}"
        ));
      },
    };
    assert!(rejection.to_string().contains("already exists"));

    let credentials = LoginCredentials {
      username: winner.username,
      password: winner.password,
    };
    let account = users::authenticate(&pool, &credentials).await.unwrap();
    assert_eq!(account.role, GlobalRole::Admin);

    Ok(())
  }
}
