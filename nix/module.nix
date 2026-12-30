flake:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.koillection-rs;

  hasSecretFiles =
    cfg.appSecretFile != null
    || cfg.jwtPassphraseFile != null
    || cfg.database.passwordFile != null
    || cfg.database.urlFile != null
    || cfg.oidc.clientSecretFile != null;

  credentials =
    lib.optional (cfg.appSecretFile != null) "app_secret:${cfg.appSecretFile}"
    ++ lib.optional (cfg.jwtPassphraseFile != null) "jwt_passphrase:${cfg.jwtPassphraseFile}"
    ++ lib.optional (cfg.database.passwordFile != null) "db_password:${cfg.database.passwordFile}"
    ++ lib.optional (cfg.database.urlFile != null) "database_url:${cfg.database.urlFile}"
    ++ lib.optional (cfg.oidc.clientSecretFile != null) "oidc_client_secret:${cfg.oidc.clientSecretFile}";

  startScript = pkgs.writeShellScript "koillection-rs-start" ''
    set -euo pipefail

    if [ -n "''${CREDENTIALS_DIRECTORY:-}" ]; then
      if [ -r "$CREDENTIALS_DIRECTORY/app_secret" ]; then
        export APP_SECRET="$(cat "$CREDENTIALS_DIRECTORY/app_secret")"
      fi
      if [ -r "$CREDENTIALS_DIRECTORY/jwt_passphrase" ]; then
        export JWT_PASSPHRASE="$(cat "$CREDENTIALS_DIRECTORY/jwt_passphrase")"
      fi
      if [ -r "$CREDENTIALS_DIRECTORY/db_password" ]; then
        export DB_PASSWORD="$(cat "$CREDENTIALS_DIRECTORY/db_password")"
      fi
      if [ -r "$CREDENTIALS_DIRECTORY/database_url" ]; then
        export DATABASE_URL="$(cat "$CREDENTIALS_DIRECTORY/database_url")"
      fi
      if [ -r "$CREDENTIALS_DIRECTORY/oidc_client_secret" ]; then
        export OIDC_CLIENT_SECRET="$(cat "$CREDENTIALS_DIRECTORY/oidc_client_secret")"
      fi
    fi

    exec ${lib.getExe cfg.package} serve
  '';

  useLocalSocket = cfg.database.useSocket;

  # nginx connects from a loopback address, or from the listen address when that is another one
  trustedProxies = lib.unique (
    lib.optionals cfg.nginx.enable (
      [
        "127.0.0.1"
        "::1"
      ]
      ++ lib.optional (
        builtins.match "[0-9.]+|[0-9a-fA-F.]*:[0-9a-fA-F:.]+" cfg.listenAddress != null
        && !builtins.elem cfg.listenAddress [
          "0.0.0.0"
          "::"
        ]
      ) cfg.listenAddress
    )
    ++ cfg.trustedProxies
  );
in
{
  imports = [
    (lib.mkRemovedOptionModule [ "services" "koillection-rs" "enableChromium" ] ''
      koillection-rs never used Chromium, so this option only weakened the memory protection of the service.
      To scrape a page that needs JavaScript, save it in your browser and use "From File" in the scrape panel.
    '')
  ];

  options.services.koillection-rs = {
    enable = lib.mkEnableOption "koillection-rs, a Rust + Yew drop-in replacement for Koillection";

    package = lib.mkOption {
      type = lib.types.package;
      default = flake.packages.${pkgs.stdenv.hostPlatform.system}.default;
      defaultText = lib.literalExpression "inputs.koillection-rs.packages.\${pkgs.stdenv.hostPlatform.system}.default";
      description = "The koillection-rs package to use (must contain `bin/koillection-rs` and `share/koillection-rs/dist`).";
    };

    listenAddress = lib.mkOption {
      type = lib.types.str;
      default = "127.0.0.1";
      description = "IP address on which koillection-rs listens for HTTP traffic.";
    };

    port = lib.mkOption {
      type = lib.types.port;
      default = 8080;
      description = "TCP port on which koillection-rs listens (configure to avoid collisions with other services).";
    };

    user = lib.mkOption {
      type = lib.types.str;
      default = "koillection";
      description = "System user under which the koillection-rs service runs.";
    };

    group = lib.mkOption {
      type = lib.types.str;
      default = "koillection";
      description = "System group under which the koillection-rs service runs.";
    };

    dataDir = lib.mkOption {
      type = lib.types.path;
      default = "/var/lib/koillection-rs";
      description = "Base state directory for koillection-rs.";
    };

    uploadsDir = lib.mkOption {
      type = lib.types.path;
      default = "${cfg.dataDir}/uploads";
      defaultText = lib.literalExpression ''"''${config.services.koillection-rs.dataDir}/uploads"'';
      description = "Directory where user-uploaded images, files, videos, and branding assets are stored.";
    };

    jwtDir = lib.mkOption {
      type = lib.types.path;
      default = "${cfg.dataDir}/jwt";
      defaultText = lib.literalExpression ''"''${config.services.koillection-rs.dataDir}/jwt"'';
      description = "Directory where the JWT RSA keypair (`private.pem` and `public.pem`) is stored or auto-generated.";
    };

    jwtSecretKeyFile = lib.mkOption {
      type = lib.types.nullOr lib.types.path;
      default = null;
      description = "Optional path to an existing JWT private key PEM file. Defaults to `<jwtDir>/private.pem` (auto-generated on first start).";
    };

    jwtPublicKeyFile = lib.mkOption {
      type = lib.types.nullOr lib.types.path;
      default = null;
      description = "Optional path to an existing JWT public key PEM file. Defaults to `<jwtDir>/public.pem` (auto-generated on first start).";
    };

    uploadMaxFilesize = lib.mkOption {
      type = lib.types.str;
      default = "100M";
      description = "Maximum upload size (e.g. `100M`, `256M`, `1G`). Passed to `UPLOAD_MAX_FILESIZE` and nginx `client_max_body_size`.";
    };

    corsAllowOrigin = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      example = "^https://collections\\.example\\.com$";
      description = ''
        Regular expression for the other origins whose web pages may use the API with a token
        (`CORS_ALLOW_ORIGIN`). By default only localhost is allowed.
      '';
    };

    cookieSecure = lib.mkOption {
      type = lib.types.enum [
        "auto"
        "always"
        "never"
      ];
      default = "auto";
      description = ''
        Whether the login cookie is sent only over HTTPS (`COOKIE_SECURE`). With `auto`, the server
        uses the `Origin` header of the browser, or else `X-Forwarded-Proto` of the reverse proxy.
      '';
    };

    trustedProxies = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      example = [
        "10.0.5.2"
        "fd00:5::/64"
      ];
      description = ''
        IP addresses or networks of the reverse proxies whose `X-Forwarded-For` header the server
        believes (`TRUSTED_PROXIES`), to limit failed logins for each client. The nginx of
        `nginx.enable` is always included. List only proxies, not networks that clients are in.
      '';
    };

    logLevel = lib.mkOption {
      type = lib.types.str;
      default = "koillection_server=info,tower_http=info";
      description = "`RUST_LOG` filter string for server logging.";
    };

    environmentFile = lib.mkOption {
      type = lib.types.nullOr lib.types.path;
      default = null;
      example = "/run/secrets/koillection-rs.env";
      description = ''
        Path to an environment file (e.g. managed by sops-nix or agenix) containing secrets such as
        `APP_SECRET`, `JWT_PASSPHRASE`, and `DB_PASSWORD` (or `DATABASE_URL`).
        Can be used standalone or combined with the individual `*File` secret options.
        Must contain `APP_SECRET` unless `appSecretFile` is set. To change the secret, also set
        `APP_SECRET_PREVIOUS` to the old value here.
      '';
    };

    appSecretFile = lib.mkOption {
      type = lib.types.nullOr lib.types.path;
      default = null;
      example = "/run/secrets/koillection-app-secret";
      description = "Path to a file containing `APP_SECRET` (loaded securely via systemd LoadCredential). Required unless `environmentFile` provides it.";
    };

    jwtPassphraseFile = lib.mkOption {
      type = lib.types.nullOr lib.types.path;
      default = null;
      example = "/run/secrets/koillection-jwt-passphrase";
      description = "Path to a file containing `JWT_PASSPHRASE` (loaded securely via systemd LoadCredential).";
    };

    database = {
      createLocally = lib.mkOption {
        type = lib.types.bool;
        default = false;
        description = "Whether to enable `services.postgresql` and automatically provision the local database and user.";
      };

      useSocket = lib.mkOption {
        type = lib.types.bool;
        default =
          cfg.database.createLocally
          && cfg.database.passwordFile == null
          && cfg.database.urlFile == null;
        defaultText = lib.literalExpression ''
          config.services.koillection-rs.database.createLocally
          && config.services.koillection-rs.database.passwordFile == null
          && config.services.koillection-rs.database.urlFile == null
        '';
        description = ''
          Connect to local PostgreSQL over the Unix domain socket (`/run/postgresql`) using peer authentication
          (`DATABASE_URL=postgresql:///<name>?host=/run/postgresql`). Defaults to `true` when `createLocally`
          is enabled and neither `passwordFile` nor `urlFile` is set (even if `environmentFile` is used for
          `APP_SECRET` / `JWT_PASSPHRASE`; a `DATABASE_URL` inside `environmentFile` will still override it).
        '';
      };

      host = lib.mkOption {
        type = lib.types.str;
        default = "127.0.0.1";
        description = "PostgreSQL server hostname (ignored when using local Unix socket peer auth or `database.urlFile`).";
      };

      port = lib.mkOption {
        type = lib.types.port;
        default = 5432;
        description = "PostgreSQL server TCP port.";
      };

      name = lib.mkOption {
        type = lib.types.str;
        default = "koillection";
        description = "PostgreSQL database name.";
      };

      user = lib.mkOption {
        type = lib.types.str;
        default = cfg.user;
        defaultText = lib.literalExpression "config.services.koillection-rs.user";
        description = "PostgreSQL username.";
      };

      passwordFile = lib.mkOption {
        type = lib.types.nullOr lib.types.path;
        default = null;
        example = "/run/secrets/koillection-db-password";
        description = "Path to a file containing `DB_PASSWORD` (loaded securely via systemd LoadCredential).";
      };

      urlFile = lib.mkOption {
        type = lib.types.nullOr lib.types.path;
        default = null;
        example = "/run/secrets/koillection-database-url";
        description = "Optional path to a file containing a full `DATABASE_URL` connection string (overrides individual `database.*` fields).";
      };
    };

    oidc = {
      issuer = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "https://id.example.com/application/o/koillection/";
        description = "Issuer of an OpenID Connect provider through which users can sign in (`OIDC_ISSUER`), exactly as the provider shows it. `null` disables this login.";
      };

      clientId = lib.mkOption {
        type = lib.types.str;
        default = "";
        example = "koillection";
        description = "ID of the client at the provider (`OIDC_CLIENT_ID`).";
      };

      clientSecretFile = lib.mkOption {
        type = lib.types.nullOr lib.types.path;
        default = null;
        example = "/run/secrets/koillection-oidc-client-secret";
        description = "Path to a file containing `OIDC_CLIENT_SECRET` (loaded securely via systemd LoadCredential). Required unless `environmentFile` provides it.";
      };

      publicUrl = lib.mkOption {
        type = lib.types.str;
        default = "";
        example = "https://collections.example.com";
        description = "Address of the app in the browser, without a path (`OIDC_PUBLIC_URL`). The redirect address at the provider is this followed by `/api/auth/oidc/callback`.";
      };

      buttonLabel = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "Sign in with Authentik";
        description = "Text of the button on the login page (`OIDC_BUTTON_LABEL`).";
      };
    };

    nginx = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = false;
        description = "Whether to configure an nginx virtualHost reverse-proxying to koillection-rs.";
      };

      hostName = lib.mkOption {
        type = lib.types.str;
        default = "";
        example = "collections.example.com";
        description = "Hostname for the nginx virtualHost (required when `nginx.enable = true`).";
      };

      enableACME = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Whether to enable ACME (Let's Encrypt) TLS certificate provisioning on the nginx virtualHost.";
      };

      forceSSL = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Whether to redirect HTTP (80) to HTTPS (443) on the nginx virtualHost.";
      };
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        # Nix cannot look into environmentFile; the server itself refuses to start without APP_SECRET.
        assertion = cfg.appSecretFile != null || cfg.environmentFile != null;
        message = "services.koillection-rs needs an APP_SECRET: set services.koillection-rs.appSecretFile, or set services.koillection-rs.environmentFile to a file that contains APP_SECRET.";
      }
      {
        assertion = cfg.oidc.issuer == null || (cfg.oidc.clientId != "" && cfg.oidc.publicUrl != "");
        message = "services.koillection-rs.oidc.clientId and oidc.publicUrl must be set when services.koillection-rs.oidc.issuer is set.";
      }
      {
        # Without the issuer, the server would refuse to start because of the secret alone
        assertion = cfg.oidc.clientSecretFile == null || cfg.oidc.issuer != null;
        message = "services.koillection-rs.oidc.issuer must be set when services.koillection-rs.oidc.clientSecretFile is set.";
      }
      {
        assertion = !cfg.nginx.enable || cfg.nginx.hostName != "";
        message = "services.koillection-rs.nginx.hostName must be set when services.koillection-rs.nginx.enable is true.";
      }
      {
        assertion = !useLocalSocket || cfg.database.user == cfg.user;
        message = "When services.koillection-rs.database.useSocket is true, database.user must match services.koillection-rs.user for PostgreSQL peer authentication.";
      }
    ];

    users.users = lib.mkIf (cfg.user == "koillection") {
      koillection = {
        isSystemUser = true;
        group = cfg.group;
        home = cfg.dataDir;
      };
    };

    users.groups = lib.mkIf (cfg.group == "koillection") {
      koillection = { };
    };

    services.postgresql = lib.mkIf cfg.database.createLocally {
      enable = true;
      ensureDatabases = [ cfg.database.name ];
      ensureUsers = [
        {
          name = cfg.database.user;
          ensureDBOwnership = true;
        }
      ];
    };

    systemd.tmpfiles.rules = [
      "d '${cfg.dataDir}' 0750 ${cfg.user} ${cfg.group} - -"
      "d '${cfg.uploadsDir}' 0750 ${cfg.user} ${cfg.group} - -"
      "d '${cfg.jwtDir}' 0700 ${cfg.user} ${cfg.group} - -"
    ];

    systemd.services.koillection-rs = {
      description = "koillection-rs collection manager";
      wantedBy = [ "multi-user.target" ];
      after = [ "network-online.target" ] ++ lib.optional cfg.database.createLocally "postgresql.service";
      wants = [ "network-online.target" ];
      requires = lib.optional cfg.database.createLocally "postgresql.service";

      path = [
        pkgs.git
        pkgs.openssh
      ];

      environment =
        {
          LISTEN_ADDR = cfg.listenAddress;
          PORT = toString cfg.port;
          STATIC_DIR = "${cfg.package}/share/koillection-rs/dist";
          UPLOADS_DIR = toString cfg.uploadsDir;
          JWT_SECRET_KEY =
            if cfg.jwtSecretKeyFile != null then toString cfg.jwtSecretKeyFile else "${cfg.jwtDir}/private.pem";
          JWT_PUBLIC_KEY =
            if cfg.jwtPublicKeyFile != null then toString cfg.jwtPublicKeyFile else "${cfg.jwtDir}/public.pem";
          UPLOAD_MAX_FILESIZE = cfg.uploadMaxFilesize;
          COOKIE_SECURE = cfg.cookieSecure;
          RUST_LOG = cfg.logLevel;
          DB_HOST = cfg.database.host;
          DB_PORT = toString cfg.database.port;
          DB_NAME = cfg.database.name;
          DB_USER = cfg.database.user;
        }
        // lib.optionalAttrs (cfg.corsAllowOrigin != null) {
          CORS_ALLOW_ORIGIN = cfg.corsAllowOrigin;
        }
        // lib.optionalAttrs (trustedProxies != [ ]) {
          TRUSTED_PROXIES = lib.concatStringsSep "," trustedProxies;
        }
        // lib.optionalAttrs (cfg.oidc.issuer != null) {
          OIDC_ISSUER = cfg.oidc.issuer;
          OIDC_CLIENT_ID = cfg.oidc.clientId;
          OIDC_PUBLIC_URL = cfg.oidc.publicUrl;
        }
        // lib.optionalAttrs (cfg.oidc.issuer != null && cfg.oidc.buttonLabel != null) {
          OIDC_BUTTON_LABEL = cfg.oidc.buttonLabel;
        }
        // lib.optionalAttrs useLocalSocket {
          DATABASE_URL = "postgresql:///${cfg.database.name}?host=/run/postgresql";
        };

      serviceConfig = {
        Type = "simple";
        User = cfg.user;
        Group = cfg.group;
        WorkingDirectory = cfg.dataDir;
        ExecStart = if hasSecretFiles then startScript else "${lib.getExe cfg.package} serve";
        Restart = "on-failure";
        RestartSec = "5s";

        EnvironmentFile = lib.mkIf (cfg.environmentFile != null) cfg.environmentFile;
        LoadCredential = lib.mkIf hasSecretFiles credentials;

        # Hardening
        NoNewPrivileges = true;
        PrivateTmp = true;
        PrivateDevices = true;
        ProtectSystem = "strict";
        ProtectHome = true;
        ProtectKernelTunables = true;
        ProtectKernelModules = true;
        ProtectControlGroups = true;
        RestrictSUIDSGID = true;
        LockPersonality = true;
        MemoryDenyWriteExecute = true;
        ReadWritePaths = [
          cfg.dataDir
          cfg.uploadsDir
          cfg.jwtDir
        ];
      };
    };

    services.nginx = lib.mkIf cfg.nginx.enable {
      enable = true;
      recommendedProxySettings = true;
      recommendedTlsSettings = true;
      recommendedOptimisation = true;
      recommendedGzipSettings = true;

      virtualHosts.${cfg.nginx.hostName} = {
        enableACME = cfg.nginx.enableACME;
        forceSSL = cfg.nginx.forceSSL;

        extraConfig = ''
          client_max_body_size ${cfg.uploadMaxFilesize};
          add_header X-Content-Type-Options "nosniff" always;
          add_header X-Frame-Options "DENY" always;
          add_header Referrer-Policy "same-origin" always;
        '';

        locations."/" = {
          proxyPass = "http://${cfg.listenAddress}:${toString cfg.port}";
          proxyWebsockets = true;
        };
      };
    };
  };
}
