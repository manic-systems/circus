# Topology:
#
#   runner: circus with [cache_upload.nix_store], admin user over ssh-ng
#   agent:  builds and uploads as the untrusted ingest user
#   store:  sshd + nix-daemon + harmonia, the cache's Nix store
#
{
  testers,
  pkgs,
  self,
}: let
  # Test-only keys, fixed so node configs need no import from derivation.
  hostKey = pkgs.writeText "host-key" ''
    -----BEGIN OPENSSH PRIVATE KEY-----
    b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW
    QyNTUxOQAAACBOBLitiVXOfRKlrHhc3XV3fuh7/yklWKFKLa8jgFn9SgAAAIgaUsmlGlLJ
    pQAAAAtzc2gtZWQyNTUxOQAAACBOBLitiVXOfRKlrHhc3XV3fuh7/yklWKFKLa8jgFn9Sg
    AAAECYcuxj3IwSTnMm10GzrPT55URwuOdD5w8de8wI3jifhk4EuK2JVc59EqWseFzddXd+
    6Hv/KSVYoUotryOAWf1KAAAAAAECAwQF
    -----END OPENSSH PRIVATE KEY-----
  '';
  agentKey = pkgs.writeText "agent-key" ''
    -----BEGIN OPENSSH PRIVATE KEY-----
    b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW
    QyNTUxOQAAACCeDQDHmg4QQafm8Zeqo2Nz2RTwgooRoybZ96SkbGEpjwAAAIg7p51iO6ed
    YgAAAAtzc2gtZWQyNTUxOQAAACCeDQDHmg4QQafm8Zeqo2Nz2RTwgooRoybZ96SkbGEpjw
    AAAEC+0Njz+8jVb1BwzNsFQTy9M7LGdL6bq+4qHGhRPELgF54NAMeaDhBBp+bxl6qjY3PZ
    FPCCihGjJtn3pKRsYSmPAAAAAAECAwQF
    -----END OPENSSH PRIVATE KEY-----
  '';
  runnerKey = pkgs.writeText "runner-key" ''
    -----BEGIN OPENSSH PRIVATE KEY-----
    b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW
    QyNTUxOQAAACDOy/rLpVHu9xASqzT7tQkEi7I+cGnmFX4zKpmb+SsODgAAAIhOi86qTovO
    qgAAAAtzc2gtZWQyNTUxOQAAACDOy/rLpVHu9xASqzT7tQkEi7I+cGnmFX4zKpmb+SsODg
    AAAEClNOCQ70qD3HgNeH83f0FLmVALD6ZUNbC3pHw6bVH4Dc7L+sulUe73EBKrNPu1CQSL
    sj5waeYVfjMqmZv5Kw4OAAAAAAECAwQF
    -----END OPENSSH PRIVATE KEY-----
  '';
  knownHosts = pkgs.writeText "known_hosts" ''
    store ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIE4EuK2JVc59EqWseFzddXd+6Hv/KSVYoUotryOAWf1K
  '';
  agentPublicKey = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJ4NAMeaDhBBp+bxl6qjY3PZFPCCihGjJtn3pKRsYSmP";
  runnerPublicKey = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIM7L+sulUe73EBKrNPu1CQSLsj5waeYVfjMqmZv5Kw4O";
  ingestKey = "circus-ingest-1:8WsRAsEGP1ulnIFWYMI3mPs8febbwmF1YYbS7gj9LSQEpMbWvgwVtZuo8kMz1YfEgzDaRak51/2bOSsKZ1zfLw==";
  ingestPublicKey = "circus-ingest-1:BKTG1r4MFbWbqPJDM9WHxIMw2kWpOdf9mzkrCmdc3y8=";
  circusPublicKey = "circus-test-cache-1:umbC3dkmiWcreOM+p1+UWp0pJK4zOMcGqalT53h2PNw=";

  # `app` references `dep`, so the agent uploads a closure of two unsigned paths.
  testFlake = system:
    builtins.toFile "flake.nix" ''
      {
        outputs = { self, ... }: let
          seed = builtins.readFile ./seed;
          dep = derivation {
            name = "circus-store-dep";
            system = "${system}";
            builder = "/bin/sh";
            args = [ "-c" "echo dep-''${seed} > $out" ];
          };
        in {
          packages.${system}.app = derivation {
            name = "circus-store-app";
            system = "${system}";
            builder = "/bin/sh";
            args = [ "-c" "echo app-''${seed} ''${dep} > $out" ];
          };
        };
      }
    '';
in
  testers.runNixOSTest ({config, ...}: {
    name = "circus-nix-store-cache";

    nodes = {
      store = {pkgs, ...}: {
        environment.etc."ssh/test_host_ed25519_key" = {
          source = hostKey;
          mode = "0600";
        };
        services.openssh = {
          enable = true;
          hostKeys = [];
          extraConfig = "HostKey /etc/ssh/test_host_ed25519_key";
        };
        users.users = {
          circus-ingest = {
            isNormalUser = true;
            openssh.authorizedKeys.keys = [agentPublicKey];
          };
          circus-admin = {
            isNormalUser = true;
            openssh.authorizedKeys.keys = [runnerPublicKey];
          };
        };
        nix.settings = {
          experimental-features = ["nix-command"];
          trusted-users = ["root" "circus-admin"];
          trusted-public-keys = [ingestPublicKey circusPublicKey];
          substituters = pkgs.lib.mkForce [];
        };
        systemd.tmpfiles.rules = ["d /nix/var/nix/gcroots/circus 0755 circus-admin users -"];
        services.harmonia.cache.enable = true;
        networking.firewall.allowedTCPPorts = [22 5000];
      };

      runner = {pkgs, ...}: {
        imports = [(import ../common/distributed-runner.nix {inherit self;})];
        virtualisation.memorySize = 2048;
        environment.etc."circus/ingest-key.sec" = {
          text = ingestKey;
          mode = "0400";
          user = "circus";
        };
        services.circus = {
          queueRunner.ssh = {
            privateKeyFile = "${runnerKey}";
            knownHostsFile = knownHosts;
          };
          settings = {
            server.require_api_key_for_reads = false;
            cache_upload = {
              enabled = true;
              fail_build_on_upload_error = true;
              store_uri = "ssh-ng://circus-ingest@store";
              nix_store = {
                admin_store_uri = "ssh-ng://circus-admin@store";
                public_url = "http://store:5000";
                gc_roots_dir = "/nix/var/nix/gcroots/circus";
                ingest_key_file = "/etc/circus/ingest-key.sec";
                verify = "nar";
              };
            };
            cache.gc = {
              max_age_days = 1;
              cleanup_interval = 5;
            };
          };
        };
      };

      agent = {
        imports = [(import ../common/distributed-agent.nix {inherit self;})];
        environment.etc."test/agent-key" = {
          source = agentKey;
          mode = "0600";
        };
        services.circus-agent.ssh = {
          privateKeyFile = "${agentKey}";
          knownHostsFile = knownHosts;
        };
      };
    };

    testScript =
      /*
      py
      */
      ''
        auth = "-H 'Authorization: Bearer circus_bootstrap_key'"
        api = "http://127.0.0.1:3000/api/v1"

        def psql(q):
            return f"""setpriv --reuid=circus --regid=circus --init-groups psql -U circus -d circus -tAc "{q}" """

        def push(seed):
            runner.succeed(
                "chown -R root:root /var/lib/circus/test-repos",
                f"echo -n {seed} > /tmp/wc/seed",
                "git -C /tmp/wc add -A",
                f"git -C /tmp/wc -c user.email=circus@manic.systems -c user.name=circus commit -qm {seed}",
                "git -C /tmp/wc push -q /var/lib/circus/test-repos/test-flake.git HEAD:refs/heads/master",
                "chown -R circus-evaluator:circus-evaluator /var/lib/circus/test-repos",
            )

        succeeded = (
            "builds b JOIN build_outputs o ON o.build = b.id "
            "JOIN narinfo_cache n ON n.store_path = o.path "
            "WHERE b.job_name LIKE '%.app' AND b.status = 'succeeded' AND n.storage = 'nix_store'"
        )
        latest = psql(f"SELECT o.path FROM {succeeded} ORDER BY b.created_at DESC LIMIT 1")

        def wait_app(count):
            runner.wait_until_succeeds(
                psql(f"SELECT count(*) FROM {succeeded}") + f" | grep -qx {count}",
                timeout=300,
            )
            return runner.succeed(latest).strip()

        start_all()

        with subtest("Services up, agent registered"):
            store.wait_for_unit("sshd.service")
            store.wait_for_open_port(5000)
            runner.wait_for_unit("circus-queue-runner.service")
            runner.wait_until_succeeds("curl -sf http://127.0.0.1:3000/health", timeout=60)
            agent.wait_for_unit("circus-agent.service")
            runner.wait_until_succeeds(
                psql("SELECT count(*) FROM builder_sessions WHERE name='agent-01' AND connected") + " | grep -qx 1",
                timeout=60,
            )

        with subtest("Agent uploads, runner publishes"):
            runner.succeed(
                "mkdir -p /var/lib/circus/test-repos",
                "git init --bare -q /var/lib/circus/test-repos/test-flake.git",
                "git init -q /tmp/wc",
                "cp ${testFlake config.node.pkgs.stdenv.hostPlatform.system} /tmp/wc/flake.nix",
            )
            push("one")
            project = runner.succeed(
                f"""curl -sf -X POST {api}/projects {auth} -H 'Content-Type: application/json' """
                """-d '{"name":"t","repository_url":"file:///var/lib/circus/test-repos/test-flake.git"}' | jq -r .id"""
            ).strip()
            runner.succeed(
                f"""curl -sf -X POST {api}/projects/{project}/jobsets {auth} -H 'Content-Type: application/json' """
                """-d '{"name":"packages","nix_expression":"packages","flake_mode":true,"enabled":true,"check_interval":10}'"""
            )
            app = wait_app(1)
            sigs = store.succeed(f"nix path-info --sigs {app}")
            assert "circus-test-cache-1:" in sigs and "circus-ingest-1:" in sigs, sigs
            # The output only ever existed on the agent and the store.
            runner.fail(f"nix-store --check-validity {app}")
            store.succeed("test -L /nix/var/nix/gcroots/circus/slot-0")

        with subtest("Clients fetch through circus and harmonia"):
            runner.succeed(
                f"nix copy --from http://127.0.0.1:3000/nix-cache --to /tmp/client "
                f"--option trusted-public-keys ${circusPublicKey} {app}"
            )
            info = runner.succeed(f"curl -sf http://127.0.0.1:3000/nix-cache/{app[11:43]}.narinfo")
            nar = next(line.split(": ")[1] for line in info.splitlines() if line.startswith("URL: "))
            location = runner.succeed(
                f"curl -s -o /dev/null -w '%{{redirect_url}}' http://127.0.0.1:3000/nix-cache/{nar}"
            )
            assert location.startswith("http://store:5000/nar/"), location

        with subtest("The ingest user cannot add unsigned paths"):
            local = agent.succeed(
                "nix-build --no-out-link -E 'derivation { name = \"unsigned\"; "
                "system = builtins.currentSystem; builder = \"/bin/sh\"; "
                "args = [ \"-c\" \"echo unsigned > $out\" ]; }'"
            ).strip()
            out = agent.fail(
                "NIX_SSHOPTS='-i /etc/test/agent-key -o UserKnownHostsFile=${knownHosts}' "
                f"nix copy --to ssh-ng://circus-ingest@store {local} 2>&1"
            )
            assert "signature" in out, out

        with subtest("GC collects aged paths and then stays idle"):
            push("two")
            fresh = wait_app(2)
            runner.succeed(psql(
                f"UPDATE narinfo_cache SET created_at = NOW() - INTERVAL '30 days', last_fetched_at = NULL "
                f"WHERE store_path = '{app}'"
            ))
            store.wait_until_fails(f"nix-store --check-validity {app}", timeout=120)
            store.succeed(f"nix-store --check-validity {fresh}")
            runner.wait_until_succeeds(
                psql(f"SELECT count(*) FROM narinfo_cache WHERE store_path = '{app}'") + " | grep -qx 0",
                timeout=60,
            )
            collected = lambda: int(runner.succeed(
                "journalctl -u circus-queue-runner -o cat | grep -c 'Automatic cache cleanup completed' || true"
            ))
            before = collected()
            runner.sleep(20)
            assert collected() == before, "GC collected with nothing unrooted"

        with subtest("A wedged store connection times out and recovers"):
            store.succeed("iptables -I INPUT -p tcp --dport 22 -j DROP", "ip6tables -I INPUT -p tcp --dport 22 -j DROP")
            push("three")
            agent.wait_until_succeeds(
                "journalctl -u circus-agent -o cat | grep -q 'store upload failed.*timed out'",
                timeout=180,
            )
            store.succeed("iptables -D INPUT -p tcp --dport 22 -j DROP", "ip6tables -D INPUT -p tcp --dport 22 -j DROP")
            before = runner.succeed(latest).strip()
            push("four")
            runner.wait_until_succeeds(f"{latest} | grep -vqx {before}", timeout=300)
      '';
  })
