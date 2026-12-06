use anyhow::{Context, Result};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Pool, Sqlite};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use tokio::sync::Mutex;

#[derive(Clone)]
pub struct Storage {
    pool: Pool<Sqlite>,
    data_root: PathBuf,
    json_lock: Arc<Mutex<()>>,
}

impl Storage {
    pub async fn open(data_root: impl AsRef<Path>) -> Result<Self> {
        let data_root = data_root.as_ref();
        let database_dir = data_root.join("database");
        let conversations_dir = data_root.join("conversations");
        let logs_dir = data_root.join("logs");
        let modifications_dir = data_root.join("modifications");

        for directory in [
            &database_dir,
            &conversations_dir,
            &logs_dir,
            &modifications_dir,
        ] {
            tokio::fs::create_dir_all(directory).await?;
        }

        let database_path = database_dir.join("jarvis.db");
        let options =
            SqliteConnectOptions::from_str(&format!("sqlite://{}", database_path.display()))?
                .create_if_missing(true)
                .foreign_keys(true);

        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(options)
            .await
            .context("failed to open jarvis SQLite database")?;

        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .context("failed to execute database migrations")?;

        Ok(Self {
            pool,
            data_root: data_root.to_path_buf(),
            json_lock: Arc::new(Mutex::new(())),
        })
    }

    pub fn pool(&self) -> &Pool<Sqlite> {
        &self.pool
    }

    pub fn data_root(&self) -> &Path {
        &self.data_root
    }

    pub fn json_lock(&self) -> Arc<Mutex<()>> {
        Arc::clone(&self.json_lock)
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{
        conversations,
        json::{conversation_path, read},
        messages,
    };

    #[tokio::test]
    async fn conversation_and_message_are_persisted_in_sqlite_and_json() {
        let data_root =
            std::env::temp_dir().join(format!("tipo-jarvis-storage-{}", uuid::Uuid::new_v4()));
        let storage = Storage::open(&data_root).await.unwrap();

        let conversation = conversations::create(&storage, Some("Teste de persistência"))
            .await
            .unwrap();
        for index in 0..50 {
            messages::append(
                &storage,
                &conversation.id,
                "user",
                &format!("Mensagem {index}"),
                None,
                Some("text"),
            )
            .await
            .unwrap();
        }

        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        conversations::rename(&storage, &conversation.id, "Conversa renomeada")
            .await
            .unwrap();
        let loaded = conversations::get(&storage, &conversation.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(loaded.message_count, 50);
        assert_eq!(loaded.title, "Conversa renomeada");
        let listed = conversations::list(&storage).await.unwrap();
        assert_eq!(loaded.updated_at, listed[0].updated_at);
        assert_eq!(loaded.messages[0].content, "Mensagem 0");

        let path = conversation_path(&data_root, &loaded).unwrap();
        assert!(read(&path).await.unwrap().is_some());

        tokio::fs::write(&path, b"{corrupted").await.unwrap();
        let recovered = conversations::get(&storage, &conversation.id)
            .await
            .unwrap()
            .unwrap();
        assert!(read(&conversation_path(&data_root, &recovered).unwrap())
            .await
            .unwrap()
            .is_some());

        conversations::delete(&storage, &conversation.id)
            .await
            .unwrap();
        storage.close().await;
        tokio::fs::remove_dir_all(data_root).await.unwrap();
    }
}
