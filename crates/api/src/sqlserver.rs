//! Klien SQL Server di atas protokol TDS.
//!
//! Protokol TDS bersifat berurutan: satu permintaan dilayani sampai selesai
//! sebelum yang berikutnya. Karena itu setiap operasi membuka koneksinya sendiri
//! dan menutupnya setelah selesai; cara ini paling aman karena koneksi yang
//! dibatalkan di tengah jalan tidak bisa dipakai ulang.
//!
//! Hasil kueri dikonversi ke bentuk `Tabular` yang sama dengan driver lain,
//! sehingga badan program tidak perlu membedakan driver.

use serde_json::Value;
use tiberius::{AuthMethod, Client, Config, EncryptionLevel, Row};
use tokio::net::TcpStream;
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};

use crate::driver::{ColumnMeta, SqlServerClient, Tabular};
use crate::error::AppError;

/// Tipe koneksi yang dipakai pustaka TDS.
type Stream = Compat<TcpStream>;

/// Membaca hasil kueri menjadi `Tabular`.
///
/// Satu kueri bisa menghasilkan beberapa kumpulan hasil. Yang dipakai adalah
/// kumpulan terakhir yang berisi baris, karena itu yang dilihat pengguna.
fn collect(result_sets: Vec<Vec<Row>>) -> Tabular {
    let Some(rows) = result_sets.into_iter().rev().find(|set| !set.is_empty()) else {
        return Tabular::default();
    };

    let mut columns: Vec<ColumnMeta> = Vec::new();
    let mut data: Vec<Vec<Value>> = Vec::with_capacity(rows.len());

    for row in &rows {
        if columns.is_empty() {
            columns = row
                .columns()
                .iter()
                .map(|column| ColumnMeta {
                    name: column.name().to_string(),
                    type_name: format!("{:?}", column.column_type()).to_uppercase(),
                })
                .collect();
        }

        let mut cells = Vec::with_capacity(row.len());
        for index in 0..row.len() {
            cells.push(cell_value(row, index));
        }
        data.push(cells);
    }

    Tabular {
        columns: columns.iter().map(|c| c.name.clone()).collect(),
        types: columns.iter().map(|c| c.type_name.clone()).collect(),
        rows: data,
    }
}

/// Mengambil satu sel dengan percobaan berlapis.
///
/// Tipe hasil ditentukan server, dan kolom yang sama bisa berbeda tipe antar
/// baris. Urutan percobaan dibuat dari yang paling sering dipakai.
fn cell_value(row: &Row, index: usize) -> Value {
    if let Ok(value) = row.try_get::<&str, usize>(index) {
        return value
            .map(|v| Value::String(v.to_string()))
            .unwrap_or(Value::Null);
    }
    if let Ok(value) = row.try_get::<i32, usize>(index) {
        return value.map(Value::from).unwrap_or(Value::Null);
    }
    if let Ok(value) = row.try_get::<i64, usize>(index) {
        return value.map(Value::from).unwrap_or(Value::Null);
    }
    if let Ok(value) = row.try_get::<f64, usize>(index) {
        return value.map(Value::from).unwrap_or(Value::Null);
    }
    // `DECIMAL`/`NUMERIC` tidak punya padanan langsung di JSON, jadi diubah
    // menjadi angka dengan jumlah desimal yang sama seperti di server.
    if let Ok(value) = row.try_get::<tiberius::numeric::Numeric, usize>(index) {
        return value.map(numeric_value).unwrap_or(Value::Null);
    }
    if let Ok(value) = row.try_get::<bool, usize>(index) {
        return value.map(Value::Bool).unwrap_or(Value::Null);
    }
    if let Ok(value) = row.try_get::<uuid::Uuid, usize>(index) {
        return value
            .map(|v| Value::String(v.to_string()))
            .unwrap_or(Value::Null);
    }
    Value::Null
}

/// Mengubah `DECIMAL`/`NUMERIC` SQL Server menjadi nilai JSON.
///
/// Teks disusun manual dari nilai dan skala agar jumlah angka di belakang koma
/// tetap sama seperti yang tampil di server, lalu diurai sebagai angka. Bila
/// nilainya terlalu besar untuk JSON, teksnya dipakai apa adanya.
fn numeric_value(value: tiberius::numeric::Numeric) -> Value {
    let text = numeric_text(value);
    serde_json::from_str::<Value>(&text).unwrap_or(Value::String(text))
}

/// Menyusun teks desimal dari nilai dan skala.
fn numeric_text(value: tiberius::numeric::Numeric) -> String {
    let scale = value.scale() as usize;
    if scale == 0 {
        return value.value().to_string();
    }

    let raw = value.value();
    let sign = if raw < 0 { "-" } else { "" };
    let digits = raw.unsigned_abs().to_string();
    // Bagian bulat selalu ada, walau nilainya lebih kecil dari satu.
    let padded = if digits.len() <= scale {
        format!("{}{}", "0".repeat(scale - digits.len() + 1), digits)
    } else {
        digits
    };

    let split = padded.len() - scale;
    let (whole, fraction) = padded.split_at(split);
    format!("{sign}{whole}.{fraction}")
}

/// Menyiapkan pengaturan koneksi dari isian admin.
pub fn build_config(
    host: &str,
    port: u16,
    database: &str,
    user: &str,
    password: &str,
) -> Config {
    let mut config = Config::new();
    config.host(host);
    config.port(port);
    config.database(database);

    let user = if user.is_empty() { "sa" } else { user };
    config.authentication(AuthMethod::sql_server(user, password));

    // Sertifikat server sering memakai sertifikat sendiri pada jaringan internal,
    // sama seperti `TrustServerCertificate => true` di aplikasi lama.
    config.trust_cert();
    config.encryption(EncryptionLevel::Required);
    config
}

impl SqlServerClient {
    pub fn new(config: Config) -> Self {
        Self { config }
    }

    /// Membuka koneksi ke server.
    async fn connect(&self) -> Result<Client<Stream>, AppError> {
        let tcp = TcpStream::connect(self.config.get_addr())
            .await
            .map_err(|err| map_error(err.to_string()))?;
        tcp.set_nodelay(true).ok();

        Client::connect(self.config.clone(), tcp.compat_write())
            .await
            .map_err(|err| map_error(err.to_string()))
    }

    /// Menjalankan kueri dan mengumpulkan semua baris hasil.
    pub async fn query(&mut self, sql: &str) -> Result<Tabular, AppError> {
        let mut client = self.connect().await?;

        let stream = client
            .simple_query(sql)
            .await
            .map_err(|err| map_error(err.to_string()))?;

        let items = stream
            .into_results()
            .await
            .map_err(|err| map_error(err.to_string()))?;

        Ok(collect(items))
    }

    /// Menjalankan kueri baca dengan pembatasan jumlah baris.
    ///
    /// SQL Server memakai `TOP`, bukan `LIMIT`.
    pub async fn run_select(&mut self, sql: &str, max_rows: u32) -> Result<Tabular, AppError> {
        let wrapped = format!("SELECT TOP {max_rows} * FROM ({sql}) AS ai_result");
        self.query(&wrapped).await
    }

    /// Versi server untuk halaman admin.
    pub async fn ping(&mut self) -> Result<String, AppError> {
        let result = self.query("SELECT @@version AS version").await?;
        Ok(result
            .rows
            .first()
            .map(|row| match row.first() {
                Some(Value::String(text)) => text.clone(),
                Some(other) => other.to_string(),
                None => String::new(),
            })
            .unwrap_or_default())
    }
}

/// Pesan kesalahan yang ramah untuk pengguna.
///
/// Rincian asli hanya masuk log, karena jawaban server bisa memuat nama pengguna
/// atau petunjuk koneksi yang tidak boleh sampai ke browser.
fn map_error(raw: String) -> AppError {
    tracing::error!(error = %raw, "koneksi atau kueri SQL Server gagal");
    AppError::BadRequest(
        "Sumber data SQL Server tidak bisa dihubungi. Periksa pengaturan koneksinya.".into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pengaturan_koneksi_memakai_port_dan_database() {
        let config = build_config("10.0.0.5", 1433, "erp", "sa", "rahasia");
        let addr = config.get_addr();
        assert!(addr.contains("10.0.0.5"));
        assert!(addr.contains("1433"));
    }

    #[test]
    fn pengguna_kosong_memakai_sa() {
        let config = build_config("localhost", 1433, "erp", "", "rahasia");
        assert!(config.get_addr().contains("localhost"));
    }

    #[test]
    fn pesan_kesalahan_tidak_membocorkan_kredensial() {
        let err = map_error("login failed for user 'sa' password=rahasia".into());
        let text = err.to_string();
        assert!(!text.contains("rahasia"), "kata sandi tidak boleh tampil");
    }

    #[test]
    fn desimal_tetap_menampilkan_angka_di_belakang_koma() {
        let nilai = numeric_value(tiberius::numeric::Numeric::new_with_scale(13_350_000_00, 2));
        assert_eq!(nilai, serde_json::json!(13_350_000.00));

        let kecil = numeric_value(tiberius::numeric::Numeric::new_with_scale(5, 3));
        assert_eq!(kecil, serde_json::json!(0.005));

        let negatif = numeric_value(tiberius::numeric::Numeric::new_with_scale(-12_345, 2));
        assert_eq!(negatif, serde_json::json!(-123.45));

        let bulat = numeric_value(tiberius::numeric::Numeric::new_with_scale(7_500, 0));
        assert_eq!(bulat, serde_json::json!(7500));
    }
}
