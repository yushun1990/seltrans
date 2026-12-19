%global debug_package %{nil}

Name:           seltrans
Version:        %{?seltrans_version}%{!?seltrans_version:0.1.4}
Release:        %{?seltrans_release}%{!?seltrans_release:1}%{?dist}
Summary:        Context-aware English reading and learning assistant for Linux

License:        MIT AND BSD-2-Clause AND Apache-2.0 AND ISC AND CDLA-Permissive-2.0
URL:            https://github.com/yushun1990/seltrans
Source0:        %{name}-%{version}.tar.gz

Requires:       hicolor-icon-theme
Requires:       wl-clipboard
Recommends:     libsecret
Recommends:     pipewire-utils
Recommends:     espeak-ng

%description
seltrans is a Linux-first English reading companion designed for reading
technical documentation, books, web pages, and terminal output on
Fedora/GNOME/Wayland.

It runs as a single resident GTK4/libadwaita instance paired with a
lightweight GUI-free trigger (seltrans-trigger) bound to a desktop shortcut
such as Alt+Q, providing contextual passage translation with inline keyword
highlighting, selective vocabulary, exhaustive expression notes, offline British DJ
and US IPA, local passage reading, dictionary pronunciation playback, and a local SQLite personal notebook.

%prep
%autosetup -n %{name}-%{version}

%install
install -Dpm 0755 bin/seltrans %{buildroot}%{_bindir}/seltrans
install -Dpm 0755 bin/seltrans-trigger %{buildroot}%{_bindir}/seltrans-trigger
install -Dpm 0644 share/applications/io.github.yushun1990.seltrans.desktop \
    %{buildroot}%{_datadir}/applications/io.github.yushun1990.seltrans.desktop
install -Dpm 0644 share/icons/hicolor/scalable/apps/io.github.yushun1990.seltrans.svg \
    %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/io.github.yushun1990.seltrans.svg
install -Dpm 0644 share/icons/hicolor/symbolic/apps/io.github.yushun1990.seltrans-symbolic.svg \
    %{buildroot}%{_datadir}/icons/hicolor/symbolic/apps/io.github.yushun1990.seltrans-symbolic.svg
for sz in 48x48 128x128 256x256; do
    install -Dpm 0644 "share/icons/hicolor/${sz}/apps/io.github.yushun1990.seltrans.png" \
        "%{buildroot}%{_datadir}/icons/hicolor/${sz}/apps/io.github.yushun1990.seltrans.png"
done
install -Dpm 0755 share/seltrans/install-autostart.py \
    %{buildroot}%{_datadir}/seltrans/install-autostart.py

install -dm 0755 %{buildroot}%{_docdir}/%{name}
install -pm 0644 doc/README.md %{buildroot}%{_docdir}/%{name}/README.md
install -pm 0644 doc/README.en.md %{buildroot}%{_docdir}/%{name}/README.en.md
install -pm 0644 doc/config.example.toml %{buildroot}%{_docdir}/%{name}/config.example.toml
install -pm 0644 doc/M1.md %{buildroot}%{_docdir}/%{name}/M1.md
install -pm 0644 doc/M3.md %{buildroot}%{_docdir}/%{name}/M3.md

install -dm 0755 %{buildroot}%{_licensedir}/%{name}
install -pm 0644 licenses/LICENSE %{buildroot}%{_licensedir}/%{name}/LICENSE
install -pm 0644 licenses/THIRD_PARTY_NOTICES.md %{buildroot}%{_licensedir}/%{name}/THIRD_PARTY_NOTICES.md
install -pm 0644 licenses/ipa-dict-LICENSE %{buildroot}%{_licensedir}/%{name}/ipa-dict-LICENSE
install -pm 0644 licenses/ipa-dict-LICENSE-CMUdict %{buildroot}%{_licensedir}/%{name}/ipa-dict-LICENSE-CMUdict

install -Dpm 0644 doc/docs/KOKORO.md %{buildroot}%{_docdir}/%{name}/docs/KOKORO.md

%files
%doc %{_docdir}/%{name}/docs
%license %{_licensedir}/%{name}/LICENSE
%license %{_licensedir}/%{name}/THIRD_PARTY_NOTICES.md
%license %{_licensedir}/%{name}/ipa-dict-LICENSE
%license %{_licensedir}/%{name}/ipa-dict-LICENSE-CMUdict
%doc %{_docdir}/%{name}/README.md
%doc %{_docdir}/%{name}/README.en.md
%doc %{_docdir}/%{name}/config.example.toml
%doc %{_docdir}/%{name}/M1.md
%doc %{_docdir}/%{name}/M3.md
%{_bindir}/seltrans
%{_bindir}/seltrans-trigger
%{_datadir}/applications/io.github.yushun1990.seltrans.desktop
%{_datadir}/icons/hicolor/scalable/apps/io.github.yushun1990.seltrans.svg
%{_datadir}/icons/hicolor/symbolic/apps/io.github.yushun1990.seltrans-symbolic.svg
%{_datadir}/icons/hicolor/48x48/apps/io.github.yushun1990.seltrans.png
%{_datadir}/icons/hicolor/128x128/apps/io.github.yushun1990.seltrans.png
%{_datadir}/icons/hicolor/256x256/apps/io.github.yushun1990.seltrans.png
%dir %{_datadir}/seltrans
%{_datadir}/seltrans/install-autostart.py

%changelog
* Sun Dec 20 2026 yushun <yushun1990@users.noreply.github.com> - 0.1.4-1
- Reduce time to first audio with optional ONNX Runtime CPU inference for Kokoro
- Balance opening phrases and shorten excess silence while keeping punctuation pauses

* Sat Dec 19 2026 yushun <yushun1990@users.noreply.github.com> - 0.1.3-1
- Show offline British DJ transcriptions alongside US IPA
- Read selections, passages and notebook contexts with optional local Kokoro speech

* Mon Dec 07 2026 yushun <yushun1990@users.noreply.github.com> - 0.1.2-1
- Add official Freedesktop hicolor brand icons (scalable SVG, symbolic SVG, and 48/128/256 PNGs) with obsidian superellipse and ascending folio design
- Integrate brand icon into desktop launcher, login autostart helper, GTK window/welcome page (with Cairo vector fallback), and About dialog

* Fri Dec 04 2026 yushun <yushun1990@users.noreply.github.com> - 0.1.1-1
- Add two-section Settings page (API configuration + interactive shortcut recorder)
- Add provider brand-logo modal dialog with automatic URL/model presets, GNOME Keyring API key storage, and live connection test

* Fri Dec 04 2026 yushun <yushun1990@users.noreply.github.com> - 0.1.0-1
- Initial v0.1.0 Fedora RPM package for seltrans and seltrans-trigger
- Includes single-page passage highlighting, collapsible header, real-human dictionary audio playback, local SQLite personal learning notebook, bilingual docs, and complete MIT/third-party license notices
