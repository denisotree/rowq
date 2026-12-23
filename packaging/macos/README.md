# macOS archives without GitHub's machines

A release normally needs nothing from here: pushing the tag makes `release.yml` build all four
targets and publish. GitHub sometimes has no macOS machine to give ("The job was not acquired
by Runner"), for hours at a time. Then GitHub builds Linux, and `release.sh` builds macOS on an
Apple silicon Mac and publishes both.

Try `gh run rerun <run-id> --failed` first; come here when that keeps failing.

## Steps

The tag is pushed. It may be older than these files: both halves take the sources from the tag,
and the way to build them from `master`.

1. Stop the run the tag started, and wait until it has ended. Never rerun it afterwards: it
   would replace the published files with others.

   ```sh
   gh run list -w release.yml -b vX.Y.Z
   gh run cancel <run-id>
   gh run watch <run-id>
   ```

2. Build Linux into a draft release, and wait for the run to succeed:

   ```sh
   gh workflow run release.yml -f tag=vX.Y.Z
   ```

3. Build and check macOS, with `master` checked out. This sends nothing:

   ```sh
   git fetch --tags
   rustup update stable
   packaging/macos/release.sh vX.Y.Z
   ```

4. Publish. It builds rowq again (not its dependencies), adds the archives to the draft,
   rewrites `SHA256SUMS` over all six files, compares the hashes GitHub reports, publishes the
   release and starts `apt.yml`:

   ```sh
   packaging/macos/release.sh vX.Y.Z --publish
   ```

If step 4 stops before "Publishing", the release is still a draft: run it again. That also
holds when the upload was cut short and the draft lost its `SHA256SUMS`: the Linux files are
checked against the hashes GitHub reports.

## Which macOS the binaries run on

macOS 11 and newer, on both processors: `MACOSX_DEPLOYMENT_TARGET` in `release.yml` and in
`release.sh`. `check.sh` runs after each build, here and on GitHub, and refuses a binary whose
C or C++ was built for a newer macOS: it would name macOS 11 and not start there.

## What it needs

Xcode or its command line tools, rustup, `jq`, Rosetta (the Intel binary is started to check it)
and `gh`, signed in with write access to the repository.

`tests/release_workflow_tests.rs` keeps the script and `release.yml` in step.
