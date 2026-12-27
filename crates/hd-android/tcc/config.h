/* What `configure` of TinyCC would write, for a compiler that runs on Android.
   It needs no headers and libraries: the program brings its own. */
#define TCC_VERSION "0.9.28rc"
#define GCC_MAJOR 18
#define GCC_MINOR 0
#define CC_NAME CC_clang
#define TARGETOS_ANDROID 1
#define CONFIG_TCC_PIE 1
#define CONFIG_NEW_DTAGS 1
#define CONFIG_TCC_PREDEFS 1
#define CONFIG_TCC_SYSINCLUDEPATHS "{B}/include"
#define CONFIG_TCC_LIBPATHS "{B}"
#define CONFIG_TCC_CRTPREFIX "{B}"
#define CONFIG_TCC_ELFINTERP "/system/bin/linker64"
#if defined __aarch64__
# define TCC_TARGET_ARM64 1
#else
# define TCC_TARGET_X86_64 1
#endif
