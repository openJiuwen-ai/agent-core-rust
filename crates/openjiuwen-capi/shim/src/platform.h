#ifndef JIUWEN_SHIM_PLATFORM_H
#define JIUWEN_SHIM_PLATFORM_H

// The shim is consumed as a shared library on both ELF/Unix and Windows.
// Keep the public export spelling in one place so the Linux visibility flags
// and the Windows import/export model do not diverge.
#if defined(_WIN32) || defined(__CYGWIN__)
#  if defined(JIUWEN_SHIM_BUILD)
#    define JIUWEN_SHIM_EXPORT __declspec(dllexport)
#  else
#    define JIUWEN_SHIM_EXPORT __declspec(dllimport)
#  endif
#else
#  define JIUWEN_SHIM_EXPORT __attribute__((visibility("default")))
#endif

#endif // JIUWEN_SHIM_PLATFORM_H
