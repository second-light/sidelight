// A tweak that does nothing: signing tests inject it into the test app.
__attribute__((constructor)) static void tweak_loaded(void) {}
