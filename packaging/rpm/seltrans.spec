%global debug_package %{nil}

Name:           seltrans
Version:        %{?seltrans_version}%{!?seltrans_version:0.1.0}
Release:        %{?seltrans_release}%{!?seltrans_release:1}%{?dist}
Summary:        Context-aware English reading and learning assistant for Linux

License:        MIT
URL:            https://github.com/yushun1990/seltrans
Source0:        %{name}-%{version}.tar.gz

Requires:       wl-clipboard
Recommends:     pipewire-utils
Recommends:     espeak-ng

%description
seltrans is a Linux-first English reading companion designed for reading
technical documentation, books, web pages, and terminal output on
Fedora/GNOME/Wayland.

It runs as a single resident GTK4/libadwaita instance paired with a
lightweight GUI-free trigger (seltrans-trigger) bound to a desktop shortcut
such as Alt+Q, providing contextual passage translation with inline keyword
highlighting, selective vocabulary, exhaustive expression notes, offline US
IPA, dictionary pronunciation playback, and a local SQLite personal notebook.

%prep
%autosetup -n %{name}-%{version}

%install
install -Dpm 0755 bin/seltrans %{buildroot}%{_bindir}/seltrans
install -Dpm 0755 bin/seltrans-trigger %{buildroot}%{_bindir}/seltrans-trigger
install -Dpm 0644 share/applications/io.github.yushun1990.seltrans.desktop \
    %{buildroot}%{_datadir}/applications/io.github.yushun1990.seltrans.desktop
install -Dpm 0755 share/seltrans/install-autostart.py \
    %{buildroot}%{_datadir}/seltrans/install-autostart.py

install -dm 0755 %{buildroot}%{_docdir}/%{name}
install -pm 0644 doc/README.md %{buildroot}%{_docdir}/%{name}/README.md
install -pm 0644 doc/config.example.toml %{buildroot}%{_docdir}/%{name}/config.example.toml
install -pm 0644 doc/M1.md %{buildroot}%{_docdir}/%{name}/M1.md
install -pm 0644 doc/M3.md %{buildroot}%{_docdir}/%{name}/M3.md

install -dm 0755 %{buildroot}%{_licensedir}/%{name}
install -pm 0644 licenses/ipa-dict-LICENSE %{buildroot}%{_licensedir}/%{name}/ipa-dict-LICENSE
install -pm 0644 licenses/ipa-dict-LICENSE-CMUdict %{buildroot}%{_licensedir}/%{name}/ipa-dict-LICENSE-CMUdict

%files
%license %{_licensedir}/%{name}/ipa-dict-LICENSE
%license %{_licensedir}/%{name}/ipa-dict-LICENSE-CMUdict
%doc %{_docdir}/%{name}/README.md
%doc %{_docdir}/%{name}/config.example.toml
%doc %{_docdir}/%{name}/M1.md
%doc %{_docdir}/%{name}/M3.md
%{_bindir}/seltrans
%{_bindir}/seltrans-trigger
%{_datadir}/applications/io.github.yushun1990.seltrans.desktop
%dir %{_datadir}/seltrans
%{_datadir}/seltrans/install-autostart.py

%changelog
* Thu Dec 03 2026 yushun <yushun@water-spirit.local> - 0.1.0-1
- Initial Fedora RPM package for seltrans and seltrans-trigger
- Includes single-page passage highlighting, collapsible header, real-human dictionary audio playback, and local SQLite personal learning notebook
