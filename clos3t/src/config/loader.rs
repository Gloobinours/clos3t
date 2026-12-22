use super::Config;
use super::cli::CliArgs;
use figment::{
    Figment,
    providers::{Env, Format, Serialized, Toml},
};
use std::path::Path;

fn build_config(config_file: Option<&Path>, environment: Option<Env>, cli: &CliArgs) -> Figment {
    let mut figment = Figment::from(Serialized::defaults(Config::default()));

    if let Some(path) = config_file
        && path.exists()
    {
        figment = figment.merge(Toml::file(path));
    }

    if let Some(environment) = environment {
        figment = figment.merge(environment);
    }

    figment.merge(Serialized::defaults(cli))
}

/// Loads the application's configuration.
pub fn load(cli: &CliArgs) -> Result<Config, Box<figment::Error>> {
    let config_file = Path::new("clos3t.toml");

    let figment = build_config(Some(config_file), Some(Env::prefixed("CLOSET_")), cli);

    figment.extract().map_err(Box::new)
}

// Unit tests
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn empty_cli() -> CliArgs {
        CliArgs {
            listen_addr: None,
            data_dir: None,
            max_connections: None,
        }
    }

    #[test]
    fn loads_default_configurations() {
        let figment = build_config(None, None, &empty_cli());

        let config: Config = figment.extract().unwrap();

        assert_eq!(config.listen_addr.to_string(), "127.0.0.1:9000");

        assert_eq!(config.data_dir, PathBuf::from("./clos3t-data"));

        assert_eq!(config.max_connections, 100);
    }

    use std::io::Write;

    #[test]
    fn loads_configuration_from_toml_file() {
        let mut file = tempfile::NamedTempFile::new().unwrap();

        writeln!(
            file,
            r#"
            listen_addr = "127.0.0.1:9100"
            data_dir = "./test-data"
            max_connections = 200
            "#
        )
        .unwrap();

        let figment = build_config(Some(file.path()), None, &empty_cli());

        let config: Config = figment.extract().unwrap();

        assert_eq!(config.listen_addr.to_string(), "127.0.0.1:9100");
        assert_eq!(config.data_dir, PathBuf::from("./test-data"));
        assert_eq!(config.max_connections, 200);
    }

    #[test]
    fn cli_arguments_override_toml_values() {
        let mut file = tempfile::NamedTempFile::new().unwrap();

        writeln!(
            file,
            r#"
listen_addr = "127.0.0.1:9100"
data_dir = "./toml-data"
max_connections = 200
"#
        )
        .unwrap();

        let cli = CliArgs {
            listen_addr: Some("127.0.0.1:9200".parse().unwrap()),
            data_dir: Some(PathBuf::from("./cli-data")),
            max_connections: Some(300),
        };

        let figment = build_config(Some(file.path()), None, &cli);

        let config: Config = figment.extract().unwrap();

        assert_eq!(config.listen_addr.to_string(), "127.0.0.1:9200");
        assert_eq!(config.data_dir, PathBuf::from("./cli-data"));
        assert_eq!(config.max_connections, 300);
    }
}
