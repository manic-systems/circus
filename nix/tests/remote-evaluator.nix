# Multi-VM test: runner (no local evaluator) + two standalone remote evaluators
# over TLS RPC and remote PostgreSQL.
{
  testers,
  pkgs,
  self,
}: let
  testTls =
    pkgs.runCommand "circus-remote-eval-tls" {nativeBuildInputs = [pkgs.openssl];} ''
      mkdir -p "$out"
      openssl req -x509 -newkey rsa:2048 -nodes -keyout "$out/ca.key" -out "$out/ca.crt" -days 365 -subj "/CN=circus-test-ca"
      openssl req -newkey rsa:2048 -nodes -keyout "$out/runner.key" -out "$out/runner.csr" -subj "/CN=runner"
      printf 'subjectAltName=DNS:runner\n' > "$out/ext.cnf"
      openssl x509 -req -in "$out/runner.csr" -CA "$out/ca.crt" -CAkey "$out/ca.key" -CAcreateserial \
        -out "$out/runner.crt" -days 365 -extfile "$out/ext.cnf"
    '';

  evalNode = name: token: {
    pkgs,
    lib,
    ...
  }: let
    circus-packages = self.packages.${pkgs.stdenv.hostPlatform.system};
  in {
    imports = [self.nixosModules.circus];
    virtualisation = {
      diskSize = 6 * 1000;
      memorySize = 1536;
      cores = 2;
    };
    nix.settings = {
      experimental-features = ["nix-command" "flakes"];
      substituters = lib.mkForce [];
    };
    services.circus = {
      enable = true;
      evaluatorPackage = circus-packages.circus-evaluator;
      migratePackage = circus-packages.circus-cli;
      database.createLocally = false;
      evaluator.enable = true;
      settings = {
        database.url_file = pkgs.writeText "circus-db-url" "postgresql://circus:circus_test_pw@runner:5432/circus?sslmode=disable";
        outbound.allow_internal = ["runner"];
        tracing = {
          level = "info";
          format = "compact";
        };
        evaluator = {
          inherit name;
          poll_interval = 2;
          eval_workers = 1;
          runner = {
            url = "circus+tls://runner:8443";
            token_file = pkgs.writeText "circus-eval-token-${name}" token;
            tls.ca_file = "${testTls}/ca.crt";
          };
        };
      };
    };
    systemd.services.circus-evaluator.serviceConfig.RestartSec = lib.mkForce 2;
  };
in
  testers.runNixOSTest ({config, ...}: let
    inherit (config.node.pkgs.stdenv.hostPlatform) system;
  in {
    name = "circus-remote-evaluator";

    nodes = {
      runner = {lib, ...}: {
        imports = [(import ../common/distributed-runner.nix {inherit self;})];
        virtualisation = {
          diskSize = 8 * 1000;
          memorySize = 2048;
          cores = 2;
        };
        programs.git.config.safe.directory = "*";
        networking.firewall.allowedTCPPorts = [5432 9418];
        systemd.tmpfiles.rules = ["d /srv/git 0755 root root -"];
        services.gitDaemon = {
          enable = true;
          basePath = "/srv/git";
          exportAll = true;
          repositories = ["/srv/git"];
        };
        services.postgresql = {
          enableTCPIP = true;
          authentication = lib.mkBefore "host circus circus all scram-sha-256\n";
        };
        services.circus = {
          evaluator.enable = lib.mkForce false;
          settings = {
            outbound.allow_internal = ["runner"];
            server.allowed_url_schemes = lib.mkForce ["https" "http" "git"];
            queue_runner = {
              workers = 2;
              poll_interval = lib.mkForce 2;
              local_systems = [system];
              rpc = {
                allow_plaintext = lib.mkForce false;
                tls = {
                  cert_file = "${testTls}/runner.crt";
                  key_file = "${testTls}/runner.key";
                };
                evaluator_tokens = [
                  {
                    name = "eval-1";
                    token_hash = builtins.hashString "sha256" "remote-eval-token-1";
                  }
                  {
                    name = "eval-2";
                    token_hash = builtins.hashString "sha256" "remote-eval-token-2";
                  }
                ];
              };
            };
          };
        };
      };

      eval1 = evalNode "eval-1" "remote-eval-token-1";
      eval2 = evalNode "eval-2" "remote-eval-token-2";
    };

    testScript = ''
      import json, shlex

      auth = "-H 'Authorization: Bearer circus_bootstrap_key' -H 'Content-Type: application/json'"
      api = "http://127.0.0.1:3000/api/v1"

      def psql(q):
          return f"setpriv --reuid=circus --regid=circus --init-groups psql -U circus -d circus -qtAc {shlex.quote(q)}"

      def api_post(path, payload):
          return runner.succeed(f"curl -sf -X POST {api}{path} {auth} -d {shlex.quote(json.dumps(payload))} | jq -r .id").strip()

      def write_commit(flake_text, msg):
          runner.succeed(
              f"cat > /tmp/repo-wc/flake.nix <<'EOF'\n{flake_text}\nEOF",
              "git -C /tmp/repo-wc add -A",
              f"git -C /tmp/repo-wc -c user.email=test@circus -c user.name=Test commit -qm {shlex.quote(msg)}",
              "git -C /tmp/repo-wc push -q /srv/git/remote-eval.git HEAD:refs/heads/master",
              "chmod -R a+rX /srv/git",
          )
          return runner.succeed("git -C /tmp/repo-wc rev-parse HEAD").strip()

      def wait_build_succeeded(where_sql):
          runner.wait_until_succeeds(
              psql(f"SELECT count(*) FROM builds b JOIN evaluations e ON b.evaluation_id = e.id WHERE {where_sql} AND b.status NOT IN ('pending','running')") + " | grep -qE '^ *1$'",
              timeout=120,
          )
          row = runner.succeed(psql(f"SELECT b.id || '|' || b.status || '|' || COALESCE(b.error_message,'none') FROM builds b JOIN evaluations e ON b.evaluation_id = e.id WHERE {where_sql} LIMIT 1")).strip()
          bid, status, err = row.split("|", 2)
          if status != "succeeded":
              log = runner.execute(f"cat /var/lib/circus/logs/{bid}.log 2>&1 || true")[1]
              raise AssertionError(f"build {bid} ended {status!r} ({err!r}):\n{log}")

      with subtest("Start runner without local evaluator and serve git repo"):
          runner.start()
          runner.wait_for_unit("postgresql.target")
          runner.succeed("setpriv --reuid=postgres --regid=postgres --init-groups psql -d postgres -c \"ALTER ROLE circus WITH PASSWORD 'circus_test_pw'\"")
          for unit in ("circus-server.service", "circus-queue-runner.service", "git-daemon.service"):
              runner.wait_for_unit(unit)
          for port in (3000, 5432, 8443, 9418):
              runner.wait_for_open_port(port)

          runner.succeed(
              "mkdir -p /srv/git /tmp/repo-wc",
              "git init --bare -q /srv/git/remote-eval.git",
              "git init -q /tmp/repo-wc",
              "printf 'hello-from-remote-eval\\n' > /tmp/repo-wc/path-input.txt",
          )
          commit1 = write_commit("""{
        outputs = { self, ... }: {
          packages.${system} = {
            hello = derivation {
              name = "circus-remote-eval-hello"; system = "${system}"; builder = "builtin:fetchurl";
              url = "file://" + builtins.toFile "remote-eval-hello.txt" "hello-from-remote-eval\\n";
              outputHashMode = "flat"; outputHashAlgo = "sha256";
              outputHash = "sha256-n7lYWu48KLyYlcx9l/v1w7EEYwruQUuVcL0gb48UCb4=";
            };
            from_path = derivation {
              name = "circus-remote-eval-from-path"; system = "${system}"; builder = "builtin:fetchurl";
              url = "file://" + builtins.path { path = ./path-input.txt; name = "remote-eval-path.txt"; };
              outputHashMode = "flat"; outputHashAlgo = "sha256";
              outputHash = "sha256-n7lYWu48KLyYlcx9l/v1w7EEYwruQUuVcL0gb48UCb4=";
            };
            held = derivation {
              name = "circus-remote-eval-held"; system = "${system}"; builder = "builtin:fetchurl";
              requiredSystemFeatures = [ "hold-for-gc-test" ];
              url = "file://" + builtins.toFile "remote-eval-held.txt" "held-from-remote-eval\\n";
              outputHashMode = "flat"; outputHashAlgo = "sha256";
              outputHash = "sha256-52enDuh1wzkOY2LI28xaihRlVhXScGnRey4LkSki578=";
            };
          };
        };
      }""", "initial flake")

      with subtest("Start two standalone remote evaluators over TLS RPC"):
          eval1.start(); eval2.start()
          eval1.wait_for_unit("circus-evaluator.service")
          eval2.wait_for_unit("circus-evaluator.service")
          runner.wait_until_succeeds("curl -sf http://127.0.0.1:3000/health", timeout=60)

      with subtest("Remote evaluation uploads drv + toFile + builtins.path and runner builds it"):
          project_id = api_post("/projects", {"name": "remote-eval", "repository_url": "git://runner/remote-eval.git"})
          jobset_id = api_post(f"/projects/{project_id}/jobsets", {
              "name": "packages", "nix_expression": "packages", "flake_mode": True,
              "enabled": True, "check_interval": 30, "trigger_mode": "source_change",
          })
          runner.wait_until_succeeds(psql(f"SELECT count(*) FROM evaluations WHERE jobset_id='{jobset_id}' AND commit_hash='{commit1}' AND status='completed'") + " | grep -qE '^ *1$'", timeout=120)
          assert runner.succeed(psql(f"SELECT count(*) FROM evaluations WHERE jobset_id='{jobset_id}' AND commit_hash='{commit1}'")).strip() == "1"
          assert runner.succeed(psql(f"SELECT claimed_by FROM evaluations WHERE jobset_id='{jobset_id}' AND commit_hash='{commit1}'")).strip() in ("eval-1", "eval-2")
          wait_build_succeeded(f"e.jobset_id='{jobset_id}' AND b.job_name LIKE '%hello'")
          wait_build_succeeded(f"e.jobset_id='{jobset_id}' AND b.job_name LIKE '%from_path'")
          runner.wait_until_succeeds(psql(f"SELECT count(*) FROM builds b JOIN evaluations e ON b.evaluation_id = e.id WHERE e.jobset_id='{jobset_id}' AND b.job_name LIKE '%hello' AND b.created_notified_at IS NOT NULL") + " | grep -qE '^ *1$'", timeout=30)

      with subtest("Runner GC preserves pending uploaded drv and its builtins.toFile input"):
          held_drv = runner.succeed(psql(f"SELECT b.drv_path FROM builds b JOIN evaluations e ON b.evaluation_id = e.id WHERE e.jobset_id='{jobset_id}' AND b.job_name LIKE '%held' LIMIT 1")).strip()
          assert held_drv.endswith(".drv"), f"expected held .drv, got {held_drv!r}"
          to_file = [p for p in runner.succeed(f"nix-store --query --references {shlex.quote(held_drv)}").splitlines() if "remote-eval-held.txt" in p]
          assert to_file
          runner.succeed("nix-collect-garbage")
          for p in [held_drv, *to_file]:
              runner.succeed(f"nix-store --check-validity {shlex.quote(p)}")

      with subtest("Concurrent evaluators deduplicate an interval jobset poll"):
          interval_js = api_post(f"/projects/{project_id}/jobsets", {
              "name": "interval-dedup", "nix_expression": "packages", "flake_mode": True,
              "enabled": True, "check_interval": 30, "trigger_mode": "interval",
          })
          runner.wait_until_succeeds(psql(f"SELECT count(*) FROM evaluations WHERE jobset_id='{interval_js}' AND status='completed'") + " | grep -qE '^ *1$'", timeout=120)
          assert runner.succeed(psql(f"SELECT count(*) FROM evaluations WHERE jobset_id='{interval_js}'")).strip() == "1"

      with subtest("Crash failover: expired lease from dead eval-1 is reclaimed by eval-2"):
          eval1.crash()
          failover_js = api_post(f"/projects/{project_id}/jobsets", {
              "name": "failover", "nix_expression": "packages", "flake_mode": True,
              "enabled": True, "check_interval": 3600, "trigger_mode": "source_change",
          })
          commit2 = write_commit("""{
        outputs = { self, ... }: {
          packages.${system}.failover = derivation {
            name = "circus-remote-eval-failover"; system = "${system}"; builder = "builtin:fetchurl";
            url = "file://" + builtins.toFile "remote-eval-failover.txt" "failover-from-remote-eval\\n";
            outputHashMode = "flat"; outputHashAlgo = "sha256";
            outputHash = "sha256-olTPws0miomVKCWcUaxboJwmMNeGBWh/4/vvrzEigxI=";
          };
        };
      }""", "failover flake")
          failover_eval = runner.succeed(psql(
              f"INSERT INTO evaluations (jobset_id, commit_hash, status, trigger_kind, claimed_by, claim_token, lease_expires_at) "
              f"VALUES ('{failover_js}', '{commit2}', 'running', 'manual', 'eval-1', gen_random_uuid(), NOW() - INTERVAL '5 seconds') RETURNING id"
          )).strip()
          runner.wait_until_succeeds(psql(f"SELECT count(*) FROM evaluations WHERE id='{failover_eval}' AND status='completed' AND claimed_by='eval-2'") + " | grep -qE '^ *1$'", timeout=120)
          wait_build_succeeded(f"e.id='{failover_eval}' AND b.job_name LIKE '%failover'")
          runner.wait_until_succeeds("curl -sf http://127.0.0.1:3000/health", timeout=30)
    '';
  })
