# Homebrew formula for rowq.
#
# Lives at Formula/rowq.rb in the tap repository
#   https://github.com/denisotree/homebrew-rowq
# (tuitab keeps its own tap, denisotree/homebrew-tuitab, at 0.11.4).
#
# Users install via:
#   brew tap denisotree/rowq
#   brew install rowq
#
# /release fills in the version, URLs and sha256 values for each release.

class Rowq < Formula
  desc "Query rows in tables, documents and databases from the terminal"
  homepage "https://rowq.dev"
  license "Apache-2.0"

  on_macos do
    on_arm do
      url "https://github.com/denisotree/rowq/releases/download/v1.0.5/rowq-v1.0.5-aarch64-apple-darwin.tar.gz"
      sha256 "04298da7ea9b948eef0882a520c14ad432eeda6103334ed52db1d00e39e4e90e"
      version "1.0.5"
    end
    on_intel do
      url "https://github.com/denisotree/rowq/releases/download/v1.0.5/rowq-v1.0.5-x86_64-apple-darwin.tar.gz"
      sha256 "3dfcec4294bf6344569eda8134fef133feffba99fb0251d78bcc18a740c82d9e"
      version "1.0.5"
    end
  end
  on_linux do
    on_arm do
      url "https://github.com/denisotree/rowq/releases/download/v1.0.5/rowq-v1.0.5-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "2c992bf64d583bc7147f08f0c64878e01ea47319172e2f525c316599ab5ffa00"
      version "1.0.5"
    end
    on_intel do
      url "https://github.com/denisotree/rowq/releases/download/v1.0.5/rowq-v1.0.5-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "a121510fa341f56211e21981345fec183f177ca96b18524d47e81276da65c8b3"
      version "1.0.5"
    end
  end

  def install
    bin.install "rowq"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/rowq --version")
  end
end
