# Consumer R8 rules, applied to apps that use this package (build.gradle names
# this file in consumerProguardFiles; Android Gradle Plugin 9 fails a release
# build when that file is missing).
#
# cpp-adapter.cpp binds LniLexeModule's native methods by class and method
# name (Java_com_reactnativelnilexe_LniLexeModule_*), so a renamed class or
# method breaks the native library at runtime only. The package is two small
# classes, so keep them as they are.
-keep class com.reactnativelnilexe.** { *; }
