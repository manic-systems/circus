#!/bin/sh
# gerrit_plugin stamps the jar with this key and fails the build without it.
echo "STABLE_BUILD_CIRCUS-CHECKS_LABEL $(git describe --always --dirty 2>/dev/null || echo unknown)"
