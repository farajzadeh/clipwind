UUID        := clipboard-cycler@farajzadeh
INSTALL_DIR := $(HOME)/.local/share/gnome-shell/extensions/$(UUID)
SOURCES     := metadata.json extension.js prefs.js stylesheet.css
SCHEMA      := schemas/org.gnome.shell.extensions.clipboard-cycler.gschema.xml

.PHONY: install uninstall pack enable disable prefs log clean

install: $(SOURCES) $(SCHEMA)
	mkdir -p $(INSTALL_DIR)/schemas
	cp $(SOURCES) $(INSTALL_DIR)/
	cp $(SCHEMA) $(INSTALL_DIR)/schemas/
	glib-compile-schemas $(INSTALL_DIR)/schemas/
	@echo
	@echo "Installed to $(INSTALL_DIR)"
	@echo "Log out and back in (Wayland), then run: make enable"

uninstall:
	-gnome-extensions disable $(UUID)
	rm -rf $(INSTALL_DIR)

enable:
	gnome-extensions enable $(UUID)

disable:
	gnome-extensions disable $(UUID)

prefs:
	gnome-extensions prefs $(UUID)

pack: $(SOURCES) $(SCHEMA)
	mkdir -p dist
	gnome-extensions pack --force --out-dir=dist .
	@echo "Created dist/$(UUID).shell-extension.zip"

log:
	journalctl --user -f -o cat | grep --line-buffered -iE 'clipboard|JS ERROR'

clean:
	rm -rf dist schemas/gschemas.compiled
