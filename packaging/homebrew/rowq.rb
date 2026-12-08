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
      url "https://github.com/denisotree/rowq/releases/download/v1.0.4/rowq-v1.0.4-aarch64-apple-darwin.tar.gz"
      sha256 "24e13bf3cc75c385ac08f35e3c9b9cada3d97ebb4e7a5e9cb1008329e72a7e52"
      version "1.0.4"
    end
    on_intel do
      url "https://github.com/denisotree/rowq/releases/download/v1.0.4/rowq-v1.0.4-x86_64-apple-darwin.tar.gz"
      sha256 "a77c7e7f6593e851f2cd6c25fe495063fae440187cda3b3a17029b7206283b54"
      version "1.0.4"
    end
  end
  on_linux do
    on_arm do
      url "https://github.com/denisotree/rowq/releases/download/v1.0.4/rowq-v1.0.4-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "a2d24f97e336b8acfd22bd1a28ceb56a8405960c9bcb9a9e3a259e13cf0d5bd9"
      version "1.0.4"
    end
    on_intel do
      url "https://github.com/denisotree/rowq/releases/download/v1.0.4/rowq-v1.0.4-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "cef903a841280c232f18e5531661749baef8cd93ab189078903da2572c3835cb"
      version "1.0.4"
    end
  end

  def install
    bin.install "rowq"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/rowq --version")
  end
end
