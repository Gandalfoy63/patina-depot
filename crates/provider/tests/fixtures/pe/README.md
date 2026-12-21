# PE fixtures

Two empty Windows programs with a version resource (product version 1.4.2), built here from `version.rc`:

```
llvm-rc /fo v.res version.rc
printf 'int entry(void){return 0;}\n' > m.c
clang --target=x86_64-pc-windows-msvc -O2 -c m.c -o m64.obj
lld-link /entry:entry /subsystem:console /nodefaultlib /machine:x64 /out:version64.exe m64.obj v.res
clang --target=i686-pc-windows-msvc -O2 -c m.c -o m32.obj
lld-link /entry:entry /subsystem:console /nodefaultlib /machine:x86 /out:version32.exe m32.obj v.res
```

They do nothing when run, and the tests only read them.
