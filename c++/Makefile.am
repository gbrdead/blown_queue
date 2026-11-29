dist_noinst_DATA = $(srcdir)/LICENSE $(srcdir)/DoxygenLayout.xml
EXTRA_DIST = $(builddir)/apidocs


AM_CPPFLAGS = -I$(srcdir)/src
DISTCLEANFILES = blown_queue_config.h


voidland_includedir = $(includedir)/voidland/blown_queue

dist_voidland_include_HEADERS = \
    src/voidland/blown_queue/MpmcPortionQueue.hpp \
    src/voidland/blown_queue/BlownQueue.hpp \
    src/voidland/blown_queue/NonBlockingQueue.hpp
nodist_voidland_include_HEADERS = blown_queue_config.h


if BUILD_TESTS

check_PROGRAMS = blown_queue_tests

blown_queue_tests_CPPFLAGS = $(AM_CPPFLAGS) $(GTEST_CPPFLAGS)
blown_queue_tests_LDADD = $(GTEST_LIBS)

blown_queue_tests_SOURCES = src/test/BlownQueueTest.cpp

endif


dist-hook: apidocs

apidocs: $(dist_voidland_include_HEADERS) @builddir@/Doxyfile DoxygenLayout.xml
	$(MKDIR_P) "@builddir@/apidocs"
	doxygen "@builddir@/Doxyfile"
	touch "@builddir@/apidocs"


clean-local:
	rm -rf "@builddir@/apidocs"
