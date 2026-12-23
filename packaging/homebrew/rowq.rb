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
      url "https://github.com/denisotree/rowq/releases/download/v1.1.0/rowq-v1.1.0-aarch64-apple-darwin.tar.gz"
      sha256 "05378fbe13b4874fbf3f3e8f20dedf7e25e695befa472f6b36bdae13e6b0cefe"
      version "1.1.0"
    end
    on_intel do
      url "https://github.com/denisotree/rowq/releases/download/v1.1.0/rowq-v1.1.0-x86_64-apple-darwin.tar.gz"
      sha256 "89a34172664b1cd4c76f0917317e0a7d2b06674d55b7518f591d5991ac38ea20"
      version "1.1.0"
    end
  end
  on_linux do
    on_arm do
      url "https://github.com/denisotree/rowq/releases/download/v1.1.0/rowq-v1.1.0-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "a080745a11dcf94921a0fe8186bae8d2d6ca98203ff6412b5366b0d28b6dc799"
      version "1.1.0"
    end
    on_intel do
      url "https://github.com/denisotree/rowq/releases/download/v1.1.0/rowq-v1.1.0-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "f47e5a8b61458ce9ed3f79228ad8091b1edd6fd8f820d7ac9ff6d51ea358e7f0"
      version "1.1.0"
    end
  end

  def install
    bin.install "rowq"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/rowq --version")
  end
end
