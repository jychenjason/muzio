cmake_minimum_required(VERSION 3.20)
project(muzio_index CXX)
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

include(FetchContent)
set(SLANG_INCLUDE_TESTS OFF CACHE BOOL "" FORCE)
set(SLANG_INCLUDE_TOOLS OFF CACHE BOOL "" FORCE)
set(SLANG_INCLUDE_PYLIB OFF CACHE BOOL "" FORCE)
set(SLANG_INCLUDE_INSTALL OFF CACHE BOOL "" FORCE)
FetchContent_Declare(slang
  GIT_REPOSITORY https://github.com/MikePopoloski/slang.git
  GIT_TAG v12.2
  GIT_SHALLOW ON)
FetchContent_MakeAvailable(slang)

find_package(SQLite3 REQUIRED)

add_executable(muzio-index src/main.cpp)
target_link_libraries(muzio-index PRIVATE slang::slang SQLite::SQLite3)

# Embed schema.sql as a C++ raw string.
file(READ ${CMAKE_CURRENT_SOURCE_DIR}/src/schema.sql MUZIO_SCHEMA)
file(WRITE ${CMAKE_CURRENT_BINARY_DIR}/gen/schema.inc "R\"SQL(${MUZIO_SCHEMA})SQL\"")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS src/schema.sql)
target_include_directories(muzio-index PRIVATE ${CMAKE_CURRENT_BINARY_DIR}/gen)
